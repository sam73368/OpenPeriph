// Fait tourner le vrai code d'OpenRGB sur un faux USB et note chaque octet envoyé.
#include <unistd.h>
#include <sys/wait.h>
#include <cstring>
#include <cstdio>
#include <functional>
#include <map>
#include <mutex>
#include <memory>
#include <deque>
#include <hidapi.h>
#include "SteelSeriesApexController.h"
#include "SteelSeriesArctis5Controller.h"
#include "SteelSeriesDevices.h"
#include "RazerController.h"
#include "RazerDevices.h"
#include "GigabyteRGBFusion2USBController.h"
#include "LogitechProtocolCommon.h"
typedef std::vector<unsigned char> B;
static bool rec = false; static std::deque<B> pend; static std::function<bool(const B&,B&)> answer;
static void out(char k,const unsigned char*d,size_t n){ B q(d,d+n),r; if(rec){printf("%c ",k);for(auto b:q)printf("%02x",b);puts("");} if(answer&&answer(q,r))pend.push_back(r);}
static int in(unsigned char*d,size_t n){ if(pend.empty())return 0; B r=pend.front();pend.pop_front(); size_t m=std::min(n,r.size()); memcpy(d,r.data(),m); return (int)m;}
extern "C" {
int hid_write(hid_device*,const unsigned char*d,size_t n){out('w',d,n);return n;}
int hid_send_feature_report(hid_device*,const unsigned char*d,size_t n){out('f',d,n);return n;}
int hid_get_feature_report(hid_device*,unsigned char*d,size_t n){return in(d,n);}
int hid_read(hid_device*,unsigned char*d,size_t n){return in(d,n);}
int hid_read_timeout(hid_device*,unsigned char*d,size_t n,int){return in(d,n);}
void hid_close(hid_device*){}
int hid_get_serial_number_string(hid_device*,wchar_t*,size_t){return -1;}
int hid_get_manufacturer_string(hid_device*,wchar_t*,size_t){return -1;}
int hid_get_product_string(hid_device*,wchar_t*,size_t){return -1;}
const wchar_t* hid_error(hid_device*){return L"";}
hid_device* hid_open_path(const char*){return nullptr;}
struct hid_device_info* hid_enumerate(unsigned short,unsigned short){return nullptr;}
void hid_free_enumeration(struct hid_device_info*){}
int hid_set_nonblocking(hid_device*,int){return 0;}
}
static hid_device* D=(hid_device*)0x10;
static RGBColor col(int i){int r=(i*37+11)&255,g=(i*91+5)&255,b=(i*151+200)&255; return ToRGBColor(r,g,b);}
static void step(const char*n){printf("# %s\n",n);}
int main(){
 // --- Apex : ouverture, couleurs, fermeture
 for(auto p: {0x161C,0x1612,0x1618,0x1610,0x1628,0x1642}){
  printf("= 1038:%04x\n",p); answer=nullptr; rec=true; step("ouverture");
  auto*k=new SteelSeriesApexController(D,(steelseries_type)0,"x",p,"n");
  for(int s=0;s<2;s++){step("couleurs"); std::vector<RGBColor> c; for(int i=0;i<112;i++)c.push_back(col(i+s*1000)); k->SetLEDsDirect(c);}
  step("fermeture"); delete k; }
 for(int p: {0x1250,0x12AA}){ printf("= 1038:%04x\n",p); hid_device_info inf{}; inf.path=(char*)"x"; step("ouverture"); SteelSeriesArctis5Controller a(D,inf,"n");
  for(int s=0;s<2;s++){step("couleurs"); a.SetColor(0,col(s*10)); a.SetColor(1,col(s*10+1));} }
 // --- Gigabyte
 for(int p: {0x8297,0x5702}){ for(int flag: {0,2}){ printf("= 048d:%04x/%d\n",p,flag); pend.clear();
  answer=[flag](const B&q,B&r){ if(q[1]!=0x60)return false; r=B(64,0); r[0]=0xCC; r[11]=flag; return true;};
  step("ouverture"); RGBFusion2USBController g(D,"x","X570 AORUS ELITE",p); g.SetStripBuiltinEffectState(-1,true);
  for(int s=0;s<2;s++){ step("couleurs"); int z[]={0,1,3,4,5,6}; for(int i=0;i<6;i++){uint32_t c=col(i+s*50); g.SetLEDEffect(z[i],1,0,0xFF,false,&c);} g.ApplyEffect(false);} } }
 // --- Logitech
 for(int p: {0xC332,0xC08B}){ printf("= 046d:%04x\n",p); pend.clear(); rec=false;
  answer=[](const B&q,B&r){ r=B(20,0); r[0]=0x11; r[1]=q[1]; r[2]=q[2]; r[3]=q.size()>3?q[3]:0; const unsigned char*a=&q[4];
   int f=q[3]>>4; if(q[2]==0&&f==0){int id=a[0]<<8|a[1]; r[4]= id==0x8070?2: id==0x2201?3: id==0x8060?4: id==0x8100?5: id==0x0005?6:0;}
   else if(q[2]==0&&f==1){r[4]=4;r[5]=2;}
   else if(q[2]==2&&f==0)r[4]=2; else if(q[2]==2&&f==1){r[4]=a[0];r[5]=0;r[6]=a[0]+1;r[7]=4;} else if(q[2]==2&&f==2){r[4]=a[0];r[5]=a[1];r[6]=0;r[7]=a[1];}
   else if(q[2]==6&&f==0)r[4]=4; else if(q[2]==6&&f==1)memcpy(&r[4],"G502",4); else if(q[2]==6&&f==2)r[4]=3; return true;};
  usages u; u.emplace(2,D); logitech_device m((char*)"x",u,0xFF,false); rec=true; step("mode direct"); m.setDirectMode(true);
  for(int s=0;s<2;s++){ step("couleurs"); for(int z=0;z<(int)m.getLED_count();z++){RGBColor c=col(z+s*10); m.setMode(1,0,z,RGBGetRValue(c),RGBGetGValue(c),RGBGetBValue(c),100);} }
  step("mode souris"); m.setDirectMode(false); }
 // --- Razer : tous les modèles
 answer=nullptr;
 for(unsigned i=0;i<RAZER_NUM_DEVICES;i++){ const razer_device*d=device_list[i]; rec=false; pend.clear();
  unsigned n=0; for(int z=0;z<RAZER_MAX_ZONES;z++) if(d->zones[z]) n+=d->zones[z]->rows*d->zones[z]->cols;
  printf("= 1532:%04x\n",d->pid); 
  RazerController*r=new RazerController(D,D,"x",d->pid,"n"); rec=true; fflush(stdout); if(int pid=fork()){rec=false;int st;waitpid(pid,&st,0);if(st)fprintf(stderr,"echec %04x\n",d->pid);continue;} step("luminosite"); r->SetBrightness(255);
  std::vector<RGBColor> c(d->rows*d->cols+n+600); for(size_t j=0;j<c.size();j++)c[j]=col(j); step("couleurs"); r->SetLEDs(c.data()); fflush(stdout); _exit(0); }
}
