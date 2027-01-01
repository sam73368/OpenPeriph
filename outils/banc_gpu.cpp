// Fait tourner le vrai code d'OpenRGB pour les cartes graphiques sur un faux bus et note
// chaque échange. Les suites d'appels sont celles des RGBController_*.cpp, mode « Direct ».
#include <cstdio>
#include <cstring>
#include <functional>
#include <vector>
#include "RGBController.h"
#include "i2c_smbus.h"
#include "MSIGPUController.h"
#include "EVGAGPUv2Controller.h"
#include "GigabyteRGBFusionGPUController.h"
#include "GigabyteRGBFusion2GPUController.h"
#include "AsusAuraGPUController.h"
#include "PalitGPUv2Controller.h"
#include "ZotacTuringGPUController.h"
#include "ColorfulTuringGPUController.h"
struct Faux : i2c_smbus_interface {
 s32 i2c_smbus_xfer(u8 a,char rw,u8 c,int size,i2c_smbus_data*d) override {
  if(rw==I2C_SMBUS_WRITE){ if(size==I2C_SMBUS_BYTE)printf("w %02x - %02x\n",a,c); else printf("w %02x %02x %02x\n",a,c,d->byte); }
  else if(d)d->byte=0; return 0; }
 s32 i2c_xfer(u8 a,char rw,int*n,u8*d) override { if(rw==I2C_SMBUS_WRITE){printf("w %02x - ",a);for(int i=0;i<*n;i++)printf("%02x",d[i]);puts("");} else memset(d,0,*n); return 0; }
};
i2c_smbus_interface::i2c_smbus_interface(){} i2c_smbus_interface::~i2c_smbus_interface(){}
s32 i2c_smbus_interface::i2c_smbus_write_byte(u8 a,u8 v){return i2c_smbus_xfer(a,I2C_SMBUS_WRITE,v,I2C_SMBUS_BYTE,nullptr);}
s32 i2c_smbus_interface::i2c_smbus_write_byte_data(u8 a,u8 c,u8 v){i2c_smbus_data d;d.byte=v;return i2c_smbus_xfer(a,I2C_SMBUS_WRITE,c,I2C_SMBUS_BYTE_DATA,&d);}
s32 i2c_smbus_interface::i2c_smbus_read_byte_data(u8 a,u8 c){i2c_smbus_data d;i2c_smbus_xfer(a,I2C_SMBUS_READ,c,I2C_SMBUS_BYTE_DATA,&d);return d.byte;}
s32 i2c_smbus_interface::i2c_read_block(u8 a,int*n,u8*d){return i2c_xfer(a,I2C_SMBUS_READ,n,d);}
s32 i2c_smbus_interface::i2c_write_block(u8 a,int n,u8*d){return i2c_xfer(a,I2C_SMBUS_WRITE,&n,d);}
#include "LogManager.h"
LogManager* LogManager::get(){return nullptr;} void LogManager::LogEntry(const char*,int,unsigned int,const char*,...){}
static RGBColor col(int i){int r=(i*37+11)&255,g=(i*91+5)&255,b=(i*151+200)&255; return ToRGBColor(r,g,b);}
#define RGB(c) RGBGetRValue(c),RGBGetGValue(c),RGBGetBValue(c)
static void run(const char*n,std::function<void()> start,std::function<void(int)> paint){
 printf("= %s\n# ouverture\n",n); start(); for(int s=0;s<2;s++){puts("# couleurs"); paint(s*10);} }
int main(){ Faux b;
 { MSIGPUController c(&b,0x68,"x"); run("Msi",[&]{c.MSIGPURegisterWrite(MSI_GPU_REG_BRIGHTNESS,MSI_GPU_BRIGHTNESS_MAX*MSI_GPU_BRIGHTNESS_MULTI);c.SetMode(MSI_GPU_MODE_STATIC);},
   [&](int i){c.MSIGPURegisterWrite(MSI_GPU_REG_UNKNOWN,0);c.SetRGB1(RGB(col(i)));}); }
 { EVGAGPUv2Controller c(&b,0x49,"x"); run("Evga",[&]{c.SetMode(EVGA_GPU_V2_RGB_MODE_STATIC,0,0,0,EVGA_GPU_V2_BRIGHTNESS_MAX);},[&](int i){c.SetColor(col(i),0,EVGA_GPU_V2_BRIGHTNESS_MAX);}); }
 { RGBFusionGPUController c(&b,0x47,"x"); run("Fusion",[&]{c.SetMode(RGB_FUSION_GPU_MODE_STATIC,0,RGB_FUSION_GPU_BRIGHTNESS_MAX);},[&](int i){c.SetColor(RGB(col(i)));}); }
 { RGBFusionGPUController c(&b,0x62,"x"); run("Fusion/62",[&]{c.SetMode(RGB_FUSION_GPU_MODE_STATIC,0,RGB_FUSION_GPU_BRIGHTNESS_MAX);},[&](int i){c.SetColor(RGB(col(i)));}); }
 { RGBFusion2GPUController c(&b,0x50,"x"); run("Fusion2",[&]{},[&](int i){for(int z=0;z<5;z++){fusion2_config f{};f.brightness=RGB_FUSION2_GPU_BRIGHTNESS_MAX;f.speed=0;f.colors[0]=col(i+z);c.SetZone(z,RGB_FUSION2_GPU_MODE_STATIC,f);}}); }
 { AuraGPUController c(&b,0x2A,"x"); run("Aura",[&]{c.SetMode(AURA_GPU_MODE_STATIC);},[&](int i){c.SetLEDColors(RGB(col(i)));}); }
 { PalitGPUv2Controller c(&b,0x49,"x"); run("Palit",[&]{},[&](int i){c.SetDirect(RGB(col(i)),255);}); }
 { ZotacTuringGPUController c(&b,0x49,"x"); run("Zotac",[&]{},[&](int i){c.SetMode(col(i),ZOTAC_GPU_MODE_STATIC,0);}); }
 { ColorfulTuringGPUController c(&b,0x50,"x"); run("Colorful",[&]{},[&](int i){c.SetDirect(col(i),false);}); }
}
