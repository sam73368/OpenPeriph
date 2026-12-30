// Relève, avec le code d'OpenRGB, la touche de chaque case des claviers Razer.
#include "RazerDevices.h"
#include "KeyboardLayoutManager.h"
#include <cstdio>
int main(){
  for(unsigned i=0;i<RAZER_NUM_DEVICES;i++){
    const razer_device* d=device_list[i];
    printf("D|%04X|%s|%d|%u|%u\n",d->pid,d->name.c_str(),(int)d->type,d->rows,d->cols);
    unsigned off=0;
    for(int z=0;z<RAZER_MAX_ZONES&&d->zones[z];z++){
      const razer_zone* q=d->zones[z];
      printf("Z|%s|%u|%u|%u\n",q->name.c_str(),q->rows,q->cols,off);
      if(d->layout&&(q->name==ZONE_EN_KEYBOARD||q->name=="Keypad")&&(d->layout->base_size!=KEYBOARD_SIZE::KEYBOARD_SIZE_EMPTY||!d->layout->edit_keys.empty())){
        for(int iso=0;iso<2;iso++){
          KeyboardLayoutManager k(iso?KEYBOARD_LAYOUT::KEYBOARD_LAYOUT_ISO_QWERTY:KEYBOARD_LAYOUT::KEYBOARD_LAYOUT_ANSI_QWERTY,d->layout->base_size,d->layout->key_values);
          keyboard_keymap_overlay_values t=*d->layout; k.ChangeKeys(t);
          k.GetKeyMap(KEYBOARD_MAP_FILL_TYPE_INDEX,q->rows,q->cols);
          for(unsigned r=0;r<q->rows;r++)for(unsigned c=0;c<q->cols;c++){std::string n=k.GetKeyNameAt(r,c); if(!n.empty())printf("K%d|%u|%s\n",iso,off+r*q->cols+c,n.c_str());}
        }
      }
      off+=q->rows*q->cols;
    }
  }
}
