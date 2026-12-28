// Passe en revue tous les pilotes USB d'OpenRGB : chacun est ouvert sur un faux USB,
// mis en mode « Direct », puis reçoit des images codées. Sort une ligne JSON par appareil.
#include "DetectionManager.h"
#include <unistd.h>
#include <sys/wait.h>
#include <sys/syscall.h>
#include <dirent.h>
#include <signal.h>
#include <chrono>
#include <deque>
#include <map>
using clk=std::chrono::steady_clock;
typedef std::vector<unsigned char> B;
struct Msg{char k;int pause;B d;};
static std::vector<Msg> log_; static int VAR=0; static int reads=0,other=0; static pid_t mainT; static B lastq; static clk::time_point lastT;
static int budget=0;
static pid_t tid(){return syscall(SYS_gettid);}
static void out(char k,const unsigned char*d,size_t n){ if(tid()!=mainT){other++;return;} auto now=clk::now(); int ms=std::chrono::duration_cast<std::chrono::microseconds>(now-lastT).count()/1000; log_.push_back({k,log_.empty()?0:ms,B(d,d+n)}); lastq=log_.back().d; budget=3; if(log_.size()>20000)_exit(9); lastT=clk::now(); }
static int curVid=0,curPid=0; static std::string curName;
static int in(unsigned char*d,size_t n,bool feat){ if(tid()==mainT)reads++;
 if(curVid==0x1B1C&&lastq.size()>2&&lastq[1]==0x0E&&lastq[2]==0x01){ if(!feat&&budget--<=0)return 0; memset(d,0,n); if(n>0x18){ bool mat=curName.find("MM")!=std::string::npos||curName.find("ST100")!=std::string::npos; bool kb=curName.find(" K")!=std::string::npos||curName.find("Strafe")!=std::string::npos; d[8]=1;d[9]=2; d[0x14]=mat?0xC2:kb?0xC0:0xC1; d[0x0E]=curPid>>8; d[0x0F]=curPid; if(curName.find("ST100")!=std::string::npos){d[0x0F]=0x0A;d[0x0E]=0x34;} } return n; }
 if(VAR==0)return 0; if(!feat&&budget--<=0)return 0;
 if(VAR==1){size_t m=std::min(n,lastq.size());memcpy(d,lastq.data(),m);return m;}
 unsigned char id=d[0]; for(size_t i=0;i<n;i++)d[i]=VAR==3?0:VAR==4?(i*29+3)&0x3F:(i*73+41)&0x7F; if(feat)d[0]=id; if(VAR>=3&&n>1)d[1]=1; return n;}
extern "C" {
int hid_init(){return 0;} int hid_exit(){return 0;}
int hid_write(hid_device*,const unsigned char*d,size_t n){out('w',d,n);return n;}
int hid_send_feature_report(hid_device*,const unsigned char*d,size_t n){out('f',d,n);return n;}
int hid_get_feature_report(hid_device*,unsigned char*d,size_t n){return in(d,n,true);}
int hid_get_input_report(hid_device*,unsigned char*d,size_t n){return in(d,n,true);}
int hid_send_output_report(hid_device*,const unsigned char*d,size_t n){out('o',d,n);return n;}
int hid_read(hid_device*,unsigned char*d,size_t n){return in(d,n,false);}
int hid_read_timeout(hid_device*,unsigned char*d,size_t n,int){return in(d,n,false);}
void hid_close(hid_device*){}
int hid_get_serial_number_string(hid_device*,wchar_t*b,size_t){b[0]=L'0';b[1]=0;return 0;}
int hid_get_manufacturer_string(hid_device*,wchar_t*b,size_t){b[0]=L'M';b[1]=0;return 0;}
int hid_get_product_string(hid_device*,wchar_t*b,size_t){b[0]=L'P';b[1]=0;return 0;}
int hid_get_indexed_string(hid_device*,int,wchar_t*b,size_t){b[0]=L'P';b[1]=0;return 0;}
int hid_get_report_descriptor(hid_device*,unsigned char*,size_t){return -1;}
const wchar_t* hid_error(hid_device*){return L"";}
hid_device* hid_open_path(const char*){return (hid_device*)0x10;}
hid_device* hid_open(unsigned short,unsigned short,const wchar_t*){return (hid_device*)0x10;}
struct hid_device_info* hid_enumerate(unsigned short,unsigned short){return nullptr;}
void hid_free_enumeration(struct hid_device_info*){}
int hid_set_nonblocking(hid_device*,int){return 0;}
}
struct Det{std::string name;HIDDeviceDetectorFunction f;HIDWrappedDeviceDetectorFunction w;int vid,pid,iface,page,usage;};
static std::vector<Det>& dets(){static std::vector<Det> d;return d;}
DetectionManager::DetectionManager(){} DetectionManager::~DetectionManager(){}
DetectionManager* DetectionManager::get(){static DetectionManager d;return &d;}
void DetectionManager::RegisterHIDDeviceDetector(std::string n,HIDDeviceDetectorFunction f,int v,int p,int i,int up,int u,bool,int){dets().push_back({n,f,nullptr,v,p,i,up,u});}
void DetectionManager::RegisterHIDWrappedDeviceDetector(std::string n,HIDWrappedDeviceDetectorFunction f,int v,int p,int i,int up,int u,bool,int){dets().push_back({n,nullptr,f,v,p,i,up,u});}
void DetectionManager::RegisterI2CBusDetector(I2CBusDetectorFunction){} void DetectionManager::RegisterDeviceDetector(std::string,DeviceDetectorFunction,bool){} void DetectionManager::RegisterDynamicDetector(std::string,DynamicDetectorFunction){}
void DetectionManager::RegisterI2CDeviceDetector(std::string,I2CDeviceDetectorFunction,bool){} void DetectionManager::RegisterI2CDRAMDeviceDetector(std::string,I2CDRAMDeviceDetectorFunction,uint16_t,uint8_t,bool){}
void DetectionManager::RegisterI2CPCIDeviceDetector(std::string,I2CPCIDeviceDetectorFunction,uint16_t,uint16_t,uint16_t,uint16_t,uint8_t,bool){} void DetectionManager::RegisterUSBSerialDeviceDetector(std::string,USBSerialDeviceDetectorFunction,int,int,bool){}
void DetectionManager::RegisterPreDetectionHook(PreDetectionHookFunction){} void DetectionManager::RegisterCustomUdevRule(std::string,std::string){} void DetectionManager::RegisterRGBController(RGBController*,const std::string&){} void DetectionManager::UnregisterRGBController(RGBController*){}
std::vector<RGBController*>& DetectionManager::GetRGBControllers(){return rgb_controllers;} std::vector<i2c_smbus_interface*>& DetectionManager::GetI2CBuses(){return i2c_buses;}
void DetectionManager::LockRGBControllers(){} void DetectionManager::UnlockRGBControllers(){}
static int threads(){int n=0;DIR*d=opendir("/proc/self/task");while(auto*e=readdir(d))if(e->d_name[0]!='.')n++;closedir(d);return n;}
static std::string js(const std::string&s){return json(s).dump(-1,' ',true,json::error_handler_t::replace);}
static void dump(const char*n){ printf("[%s,[",js(n).c_str()); bool c=false; for(auto&m:log_){printf("%s[\"%c\",%d,\"",c?",":"",m.k,m.pause);c=true; for(auto b:m.d)printf("%02x",b); printf("\"]");} printf("]]"); log_.clear(); lastT=clk::now(); }
static void one(const Det&d,int idx){
 mainT=tid(); alarm(20); curVid=d.vid;curPid=d.pid;curName=d.name; lastT=clk::now();
 hid_device_info i{}; i.path=(char*)"x"; i.vendor_id=d.vid; i.product_id=d.pid; i.interface_number=d.iface<0?0:d.iface; i.usage_page=d.page<0?0:d.page; i.usage=d.usage<0?0:d.usage; i.release_number=0x0100; i.serial_number=(wchar_t*)L"0"; i.manufacturer_string=(wchar_t*)L"M"; i.product_string=(wchar_t*)L"P"; i.bus_type=HID_API_BUS_USB;
 hidapi_wrapper w{}; w.hid_send_feature_report=hid_send_feature_report;w.hid_get_feature_report=hid_get_feature_report;w.hid_write=hid_write;w.hid_get_input_report=hid_get_input_report;w.hid_get_serial_number_string=hid_get_serial_number_string;w.hid_open_path=hid_open_path;w.hid_enumerate=hid_enumerate;w.hid_free_enumeration=hid_free_enumeration;w.hid_close=hid_close;w.hid_error=hid_error;
 int t0=threads(); DetectedControllers v=d.f?d.f(&i,d.name):d.w(w,&i,d.name); if(v.empty())_exit(3);
 int n=0; for(auto*c:v){ int md=-1; for(size_t m=0;m<c->modes.size();m++)if(md<0&&(c->modes[m].flags&MODE_FLAG_HAS_PER_LED_COLOR)&&strcasecmp(c->modes[m].name.c_str(),"Direct")==0)md=m;
  std::string allm; for(auto&m:c->modes)allm+=m.name+":"+std::to_string(m.flags)+",";
  printf("{\"i\":%d,\"n\":%d,\"var\":%d,\"det\":%s,\"name\":%s,\"vendor\":%s,\"type\":%d,\"vid\":%d,\"pid\":%d,\"iface\":%d,\"page\":%d,\"usage\":%d,\"leds\":[",idx,n++,VAR,js(d.name).c_str(),js(c->name).c_str(),js(c->vendor).c_str(),(int)c->type,d.vid,d.pid,d.iface,d.page,d.usage);
  for(size_t k=0;k<c->leds.size();k++)printf("%s%s",k?",":"",js(c->leds[k].name).c_str()); printf("],\"zones\":[");
  for(size_t z=0;z<c->zones.size();z++){auto&Z=c->zones[z]; printf("%s{\"name\":%s,\"n\":%u,\"max\":%u,\"h\":%u,\"w\":%u,\"map\":[",z?",":"",js(Z.name).c_str(),Z.leds_count,Z.leds_max,Z.matrix_map.height,Z.matrix_map.width); for(size_t k=0;k<Z.matrix_map.map.size();k++)printf("%s%d",k?",":"",(int)Z.matrix_map.map[k]); printf("]}");}
  printf("],\"modes\":%s,\"flags\":%d,\"steps\":[",js(allm).c_str(),md<0?-1:(int)c->modes[md].flags); dump("ouverture");
  if(md>=0&&!c->leds.empty()){ size_t N=c->colors.size(); auto put=[&](std::function<RGBColor(size_t)> f){for(size_t k=0;k<N;k++)c->colors[k]=f(k);}; auto send=[&](const char*nm){c->DeviceUpdateLEDs(); printf(",");dump(nm);};
   c->active_mode=md; if(c->modes[md].flags&MODE_FLAG_HAS_BRIGHTNESS)c->modes[md].brightness=c->modes[md].brightness_max; put([](size_t){return 0;}); c->DeviceUpdateMode(); printf(",");dump("mode");
   send("noir");send("noir");
   int bits=0; while((1u<<bits)<=3*N)bits++; for(int b=0;b<bits;b++){put([&](size_t k){auto f=[&](int ch){return ((3*k+ch+1)>>b&1)?255:0;};return ToRGBColor(f(0),f(1),f(2));}); send("code");}
   for(int s=0;s<2;s++){put([&](size_t k){int j=(int)k+s*1000;int r=(j*37+11)&255,g=(j*91+5)&255,b=(j*151+200)&255;return ToRGBColor(r,g,b);}); send("image");}
   put([](size_t){return 0x00FFFFFF;}); send("blanc"); }
  printf("],\"reads\":%d,\"threads\":%d,\"other\":%d}\n",reads,threads()-t0,other); }
 fflush(stdout); for(int sg:{SIGSEGV,SIGABRT,SIGALRM,SIGBUS,SIGFPE})signal(sg,[](int){_exit(0);}); n=0; for(auto*c:v){ log_.clear(); alarm(4); c->DeviceSaveMode(); printf("{\"i\":%d,\"n\":%d,\"var\":%d,\"garde\":",idx,n++,VAR); dump("enregistre"); printf("}\n"); fflush(stdout);} n=0; for(auto*c:v){ log_.clear(); lastT=clk::now(); std::vector<Msg> keep; alarm(4); delete c; printf("{\"i\":%d,\"n\":%d,\"var\":%d,\"fin\":",idx,n++,VAR); dump("fermeture"); printf("}\n"); fflush(stdout);} _exit(0); }
int main(int a,char**v){ auto&D=dets(); fprintf(stderr,"%zu détecteurs\n",D.size()); int from=a>1?atoi(v[1]):0,to=a>2?atoi(v[2]):D.size(),step=a>3?atoi(v[3]):1;
 for(int i=from;i<to&&i<(int)D.size();i+=step){ if(D[i].vid<=0||D[i].pid<=0)continue; bool alt=false; for(VAR=0;VAR<5;VAR++){ if(!alt&&VAR==3)break; if(alt&&VAR<3)continue; fflush(stdout); int p=fork(); if(!p)one(D[i],i); int st; waitpid(p,&st,0); if(st&&VAR==0&&!(WIFSIGNALED(st)&&WTERMSIG(st)==11&&0)){alt=true;} if(st&&VAR==3)printf("{\"i\":%d,\"var\":0,\"det\":%s,\"vid\":%d,\"pid\":%d,\"echec\":%d}\n",i,js(D[i].name).c_str(),D[i].vid,D[i].pid,WIFSIGNALED(st)?-WTERMSIG(st):WEXITSTATUS(st)); if(st&&VAR!=0&&VAR<3)continue; if(st&&VAR==3)break; } } }
