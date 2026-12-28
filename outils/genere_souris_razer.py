import re,ast
R='/home/claude/ref/rz/r/'
ids=dict((a,int(b,16)) for a,b in re.findall(r'#define (USB_DEVICE_ID_RAZER_\w+)\s+(0x[0-9A-Fa-f]+)',open(R+'driver/razermouse_driver.h').read()))
src=open(R+'driver/razermouse_driver.c').read()
def body(n):
    m=re.search(r'static ssize_t '+n+r'\(.*?\n\}\n',src,re.S); return m.group(0)
def blocks(b):
    out=[]
    for sw in re.findall(r'switch\(device->usb_pid\) \{(.*?)\n    \}\n',b,re.S):
        cur=[];L=[]
        for part in re.split(r'((?:\s*case \w+:[^\n]*\n)+)',sw):
            c=re.findall(r'case (\w+):',part)
            if c and not re.search(r'request|varstore|return',part): cur=c
            else:
                L.append((cur,part)); cur=[]
        out.append(L)
    return out
tx=lambda s: (lambda m:int(m.group(1),16) if m else None)(re.search(r'transaction_id\.id = (0x[0-9a-fA-F]+)',s))
D={}
for cs,p in blocks(body('razer_attr_write_dpi'))[1]:
    for c in cs:
        if tx(p): D[ids[c]]=tx(p)
P={}
b=blocks(body('razer_attr_write_poll_rate'))
for cs,p in b[0]:
    k=2 if 'polling_rate2' in p else 1 if 'set_polling_rate(' in p else 0
    if k and tx(p):
        for c in cs:P[ids[c]]=(k,tx(p),0)
for cs,p in b[1]:
    for c in cs:
        if ids[c] in P:P[ids[c]]=(P[ids[c]][0],P[ids[c]][1],tx(p))
# DPI et fréquences max
py=open(R+'daemon/openrazer_daemon/hardware/mouse.py').read()
cl={}
for m in re.finditer(r'^class (\w+)\((\w+)\):\n(.*?)(?=^class |\Z)',py,re.S|re.M):
    n,par,t=m.groups(); d=dict(cl.get(par,{}))
    for k in('USB_PID','DPI_MAX'):
        x=re.search(r'^    '+k+r' = (\w+)',t,re.M)
        if x:d[k]=int(x.group(1),0)
    x=re.search(r'^    POLL_RATES = \[([\d, ]+)\]',t,re.M)
    if x:d['R']=[int(v) for v in x.group(1).split(',')]
    cl[n]=d
info={d['USB_PID']:d for d in cl.values() if 'USB_PID' in d}
tab=open('/home/claude/openperiph/src/drivers/razer/table.rs').read()
have=set(int(x,16) for x in re.findall(r'pid: (0x[0-9A-Fa-f]+)',tab)) or set(int(x,16) for x in re.findall(r'\((0x[0-9A-Fa-f]{4})',tab))
rows=[]
for pid in sorted(D):
    if pid not in have or pid not in info or 'DPI_MAX' not in info[pid]:continue
    k,t,t2=P.get(pid,(0,0,0)); r=max(info[pid].get('R',[125,500,1000])) if k else 0
    rows.append(f"    MouseSpec {{ pid: {pid:#06x}, dpi_max: {info[pid]['DPI_MAX']}, txid: {D[pid]:#04x}, rate_max: {r}, rate_new: {'true' if k==2 else 'false'}, rate_txid: {t:#04x}, rate_again: {t2 or 0:#04x} }},")
print(len(D),len(have),len(rows)); print('\n'.join(rows[:4]))
open('/home/claude/openperiph/src/drivers/razer/souris.rs','w').write('''//! DPI et fréquence des souris Razer. Table tirée d'OpenRazer (GPL-2.0-or-later).
//! Généré : ne pas modifier à la main.

pub struct MouseSpec {
    pub pid: u16,
    pub dpi_max: u16,
    pub txid: u8,
    /// 0 : fréquence non réglable.
    pub rate_max: u16,
    /// Modèles récents (jusqu'à 8000 Hz).
    pub rate_new: bool,
    pub rate_txid: u8,
    /// Certains modèles demandent un deuxième envoi avec cet identifiant.
    pub rate_again: u8,
}

pub const MICE: &[MouseSpec] = &[
'''+'\n'.join(rows)+'\n];\n')
