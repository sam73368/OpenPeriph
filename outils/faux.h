// Faux USB partagé par les bancs de comparaison.
#pragma once
#include <unistd.h>
#include <sys/wait.h>
#include <cstring>
#include <cstdio>
#include <functional>
#include <map>
#include <mutex>
#include <memory>
#include <deque>
#include <vector>
#include <hidapi.h>
#include "RGBController.h"
typedef std::vector<unsigned char> B;
static bool rec = false; static B rdesc; static std::deque<B> pend; static std::function<bool(const B&,B&)> answer;
static void out(char k,const unsigned char*d,size_t n){ B q(d,d+n),r; if(rec){printf("%c ",k);for(auto b:q)printf("%02x",b);puts("");} if(answer&&answer(q,r))pend.push_back(r);}
static int in(unsigned char*d,size_t n){ if(pend.empty())return 0; B r=pend.front();pend.pop_front(); size_t m=std::min(n,r.size()); memcpy(d,r.data(),m); return (int)m;}
extern "C" {
int hid_write(hid_device*,const unsigned char*d,size_t n){out('w',d,n);return n;}
int hid_send_feature_report(hid_device*,const unsigned char*d,size_t n){out('f',d,n);return n;}
int hid_get_feature_report(hid_device*,unsigned char*d,size_t n){return in(d,n);}
int hid_read(hid_device*,unsigned char*d,size_t n){return in(d,n);}
int hid_read_timeout(hid_device*,unsigned char*d,size_t n,int){return in(d,n);}
void hid_close(hid_device*){}
int hid_get_report_descriptor(hid_device*,unsigned char*d,size_t n){size_t m=std::min(n,rdesc.size());memcpy(d,rdesc.data(),m);return (int)m;}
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
