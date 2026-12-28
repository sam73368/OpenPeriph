// Protocoles communs : Logitech HID++ récent et norme LampArray.
#include "faux.h"
#include "LogitechHIDPP20Controller.h"
#include "HIDLampArrayController.h"
static bool logi(int kind,const B&q,B&r){ r=B(20,0); r[0]=0x11; memcpy(&r[1],&q[1],3); const unsigned char*a=&q[4]; int i=q[2],f=q[3]>>4;
 if(q[0]==0x12)return true;
 static const int tab[4][10]={{},{0,1,0x8071,0x2201,0,0x8100,5,0,0,0},{0,1,0x8071,0,0,0x8100,5,0x8081,0,0},{0,1,0,0,0,0,5,0,0x8080,0x8070}};
 if(i==0&&f==0){int id=a[0]<<8|a[1]; for(int k=1;k<10;k++)if(id&&tab[kind][k]==id)r[4]=k;}
 else if(i==1&&f==0)r[4]=9; else if(i==1&&f==1){r[4]=tab[kind][a[0]]>>8;r[5]=tab[kind][a[0]];}
 else if(i==0&&f==1){r[4]=4;r[5]=2;r[6]=a[2];}
 else if(i==2&&f==0){ r[4]=a[0];r[5]=a[1]; if(a[0]==0xFF)r[6]=kind==1?3:1; else if(a[1]==0xFF){r[7]=a[0]+1;r[8]=2;} else r[7]=a[1]; }
 else if(i==9&&f==0)r[4]=1; else if(i==9&&f==1){r[4]=a[0];r[6]=1;r[7]=2;} else if(i==9&&f==2){r[4]=a[0];r[5]=a[1];r[7]=a[1];}
 else if(i==6&&f==0)r[4]=4; else if(i==6&&f==1)memcpy(&r[4],"TEST",4); else if(i==6&&f==2)r[4]=kind==1?3:0;
 else if(i==7&&f==0){ for(int b=0;b<112;b++){int z=a[1]*112+b; if((z>=1&&z<=98)||(z>=104&&z<=111))r[6+b/8]|=1<<(b%8);} }
 else if(i==8&&f==0){r[5]=1;r[8]=1;r[10]=120;} else if(i==8&&f==1){r[5]=105;}
 else if(i==5&&f==2)r[4]=1;
 return true; }
int main(){
 for(int kind=1;kind<=3;kind++) for(int idx: {0xFF,1}){ if(kind==3&&idx==1)continue; printf("= hidpp/%d/%02x\n",kind,idx); fflush(stdout); if(int pid=fork()){int st;waitpid(pid,&st,0);if(st)fprintf(stderr,"echec %d\n",kind);continue;}
  answer=[kind](const B&q,B&r){return logi(kind,q,r);};
  auto*c=new LogitechHIDPP20Controller(D,"x",idx,idx!=0xFF,nullptr,kind==3?0xFF43:0xFF00,D);
  if(getenv("V"))rec=true;
  if(!c->Probe()){fprintf(stderr,"probe %d\n",kind);} c->Initialize(); c->StopPowerManager();
  auto&cap=c->GetCapabilities(); fprintf(stderr,"kind %d: zones %zu keys %zu old %d\n",kind,cap.zone_clusters.size(),cap.perkey_zone_ids.size(),(int)cap.has_perkey_8080);
  rec=true; step("controle"); c->ClaimSWControlIfNeeded(); if(kind==2)c->DoKeyboardFamilyPerKeyPrep();
  for(int s=0;s<2;s++){ step("couleurs");
   if(kind==1) for(auto&z:cap.zone_clusters){int f=0;for(auto&e:z.effects)if(e.effect_id==1)f=e.index; RGBColor k=col(z.index+s*10); c->SetZoneEffect(z.index,f,1,RGBGetRValue(k),RGBGetGValue(k),RGBGetBValue(k),0,100,0,false);}
   if(kind==2){ std::vector<std::pair<uint16_t,RGBColor>> v; for(auto z:cap.perkey_zone_ids)v.push_back({z,col(z+s*1000)}); c->SetPerKeyColors(v); c->PerKeyFrameEnd(); }
   if(kind==3){ std::vector<std::pair<uint8_t,RGBColor>> v; for(int k=4;k<=0xE7;k++)if(k<=0x65||k>=0xE0)v.push_back({(uint8_t)k,col(k+s*1000)}); c->SetPerKey8080({{1,v}}); }
   if(s==0)c->UpgradeSwControlAfterFirstPaint(); }
  step("fermeture"); c->Shutdown(); fflush(stdout); _exit(0); }
 // LampArray : 19 lumières, même descripteur que l'essai d'OpenPeriph
 printf("= lamparray\n"); rdesc={0x05,0x59,0x09,0x01,0xA1,0x01,0x15,0,0x26,255,0,0x75,8};
 auto col_=[](int id,int us,int n){B v={0x85,(unsigned char)id,0x09,(unsigned char)us,0xA1,0x02,0x95,(unsigned char)n,0x09,0x03,0xB1,0x02,0xC0};rdesc.insert(rdesc.end(),v.begin(),v.end());};
 col_(1,0x02,22);col_(2,0x20,2);col_(3,0x22,28);col_(4,0x50,50);col_(5,0x60,10);col_(6,0x70,1); rdesc.push_back(0xC0);
 fflush(stdout); struct L:HIDLampArrayController{using HIDLampArrayController::HIDLampArrayController;}; 
 pend.clear(); { B a(23,0); a[0]=1; a[1]=19; pend.push_back(a); for(int i=0;i<19;i++){B l(29,0);l[0]=3;l[1]=i;pend.push_back(l);} }
 rec=true; step("ouverture"); L c(D,"x"); fprintf(stderr,"lampes %u\n",c.GetLampCount()); step("controle"); c.SetLampArrayControlReport(0);
 for(int s=0;s<2;s++){ step("couleurs"); for(int o=0;o<19;o+=8){int n=std::min(8,19-o); unsigned short id[8]; LampArrayColor k[8]; for(int i=0;i<n;i++){id[i]=o+i;RGBColor x=col(o+i+s*100);k[i].RedChannel=RGBGetRValue(x);k[i].GreenChannel=RGBGetGValue(x);k[i].BlueChannel=RGBGetBValue(x);k[i].IntensityChannel=255;} c.SetLampMultiUpdateReport(n,o+n>=19,id,k);} }
 step("fermeture"); c.SetLampArrayControlReport(1);
}
