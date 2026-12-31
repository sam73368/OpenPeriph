import sys,re,collections,os,json
sys.path.insert(0,'/tmp/h3')
from an import *
P='/home/claude/openperiph/'
KEEP={5:'clavier',18:'clavier',6:'souris',7:'tapis',8:'casque',9:'autre',11:'autre',12:'autre',16:'autre',17:'autre'}
ss=open(P+'src/drivers/steelseries.rs').read()
mine={(0x1038,int(x,16)) for x in re.findall(r'0x1[0-9A-F]{3}\b',ss)}
ok,why,ex=results()
print('avant tri',len(ok))
q=lambda s:json.dumps(s,ensure_ascii=False)
def rng(l):
    out=[];i=0
    while i<len(l):
        j=i
        while j+1<len(l) and l[j+1]==l[j]+1:j+=1
        if j-i>=2: out.append(f"{l[i]}-{l[j]}"); i=j+1
        else: out.append(str(l[i])); i+=1
    return ','.join(out)
def colors(pos):
    a=sorted(pos); px=[];i=0
    while i<len(a):
        j=i; lamp=pos[a[i]]//3; o='RGB'[pos[a[i]]%3]
        while j+1<len(a) and a[j+1]==a[j]+1 and pos[a[j+1]]//3==lamp and 'RGB'[pos[a[j+1]]%3] not in o: j+=1; o+='RGB'[pos[a[j]]%3]
        px.append((a[i],o,lamp)); i=j+1
    runs=[]
    for s,o,l in px:
        if runs and runs[-1][1]==o:
            r=runs[-1]; st=s-r[3]
            if r[2] is None or r[2]==st: r[2]=st; r[3]=s; r[4].append(l); continue
        runs.append([s,o,None,s,[l]])
    out=[]
    for s,o,st,_,ls in runs:
        t=f'{{ octet = {s}, '
        if o!='RGB': t+=f'ordre = "{o}", '
        if st and st!=len(o): t+=f'pas = {st}, '
        out.append(t+f'lampes = "{rng(ls)}" }}')
    return out
def hx(b):
    b=bytes(b).rstrip(b'\0') or b'\0'
    return ' '.join(f'{x:02X}' for x in b)
def msg(sec,k,b,cols=[],sm=None,p=0):
    t=f'[[appareil.{sec}]]\nenvoi = "{"sortie" if k=="w" else "reglage"}"\ntaille = {len(b)}\noctets = "{hx(b)}"\n'
    if cols: t+='couleurs = ['+(cols[0]+']' if len(cols)==1 else '\n  '+',\n  '.join(cols)+',\n]')+'\n'
    if sm: t+=f'somme = {{ type = "{sm[0]}", octet = {sm[1]}, de = {sm[2]}, a = {sm[3]} }}\n'
    if p: t+=f'pause = {p}\n'
    return t
groups={}; per=collections.Counter(o['i'] for o,r in ok); drop=collections.Counter(); seen=set()
allper=collections.Counter(k[0] for k in L)
for o,r in ok:
    if o['type'] not in KEEP: drop['type']+=1; continue
    if (o['vid'],o['pid']) in mine: drop['deja']+=1; continue
    if allper[o['i']]>1: drop['plusieurs']+=1; continue
    if sum(len(m['b']) for m in r['msgs'])>9000: drop['trop gros']+=1; continue
    if o['vid']==0x048D: drop['portable']+=1; continue
    at=(o['vid'],o['pid'],o['iface'],o['page'],o['usage'])
    if at in seen: drop['doublon']+=1; continue
    seen.add(at)
    n=o['name'] if len(o['name'])>4 and o['name']!='M P' else o['det']
    n=n.replace('Asus','ASUS').strip()
    v=o['vendor'].strip(); v={'M':'','Asus':'ASUS'}.get(v,v)
    if v and not n.lower().startswith(v.lower()): 
        if n.split()[0] in('HyperX','ASUS','Corsair','SteelSeries','Roccat','MSI'): v=n.split()[0]
    if not v or len(v)>18: v=n.split()[0]
    v={'Cooler':'Cooler Master','Yang':'GaiZhongGai','Unknown':n.split()[0],'A4Tech':'Bloody','CLEVO Computers':'Clevo','MNT Research':'MNT','Pcspecialist':'Ionico'}.get(v,v)
    FR={'Scroll Wheel':'Molette','Mouse Scroll':'Molette','Wheel':'Molette','Underglow':'Dessous','Left':'Gauche','Right':'Droite','Mouse':'Souris','Keyboard':'Clavier'}
    lamps=[re.sub(r'^Keyboard( LED)?: ?','Key: ',x) or f'Lumière {i+1}' for i,x in enumerate(o['leds'])]
    lamps=[FR.get(x,re.sub(r'^(LED|Led|Mousemat LED|Mouse LED|Mousepad LED|Zone) (\d+)$',lambda m:'Lumière '+m[2],x)) for x in lamps]
    op=r['open']; ms=r['msgs']; cl=r['close']
    t=''
    pause=lambda x: 0 if x<2 else min(x,500)
    for j,m in enumerate(op): t+=msg('ouverture',m[0],bytes.fromhex(m[2]),p=pause(op[j+1][1]) if j+1<len(op) else 0)
    for j,m in enumerate(ms): t+=msg('image',m['k'],m['b'],colors(m['pos']),m.get('sum'),pause(ms[j+1]['p']) if j+1<len(ms) else 0)
    for j,m in enumerate(cl): t+=msg('fermeture',m[0],bytes.fromhex(m[2]))
    pl=None
    if o['type'] in(5,18) and sum(x.startswith('Key: ') for x in lamps)<50:
        for z in range(len(o['zones'])):
            Z=o['zones'][z]
            if Z['map'] and Z['h']*Z['w']:
                base=sum(y['n'] for y in o['zones'][:z]); pl=pl or [[0.5,1.0] for _ in lamps]
                for i,x in enumerate(Z['map']):
                    if 0<=x<len(lamps)-base: pl[base+x]=[round((i%Z['w'])/max(Z['w']-1,1),3),round((i//Z['w'])/max(Z['h']-1,1),3)]
    frames=[s[1] for s in o['steps'] if s[0]=='image']
    g=groups.setdefault((v,KEEP[o['type']],tuple(lamps),t,str(pl)),dict(models=[],o=o,frames=frames,op=op,cl=cl,pl=pl))
    g['models'].append((n,o))
print(dict(drop)); by=collections.defaultdict(list)
for k,g in groups.items(): by[k[0]].append((k,g))
# Sous Windows, ces modèles répondent sur une autre interface que sous Linux (blocs « #ifdef _WIN32 » d'OpenRGB).
WIN={**{k:(3,0xFF90,0) for k in[(0x0951,0x1711),(0x03F0,0x058F),(0x03F0,0x0591),(0x0951,0x1727)]},**{k:(3,0,0) for k in[(0x0951,0x16E5),(0x0951,0x1734),(0x03F0,0x0C8E),(0x03F0,0x038F)]},(0x0951,0x1741):(1,0xFF90,0xFF00)}
for g in groups.values():
    for _,o in g['models']:
        if (o['vid'],o['pid']) in WIN: o['iface'],o['page'],o['usage']=WIN[o['vid'],o['pid']]
os.system(f'cd {P}pilotes && ls *.toml | grep -v ^enceintes-micros | xargs rm -f'); os.makedirs(P+'pilotes',exist_ok=True); ref=[]; files=[]; tot=0
for v in sorted(by,key=str.lower):
    fn=re.sub(r'[^a-z0-9]+','-',v.lower()).strip('-'); out=f'# {v} : relevé en faisant tourner OpenRGB (GPL-2.0-or-later) sur un faux USB.\n# Généré par outils/, ne pas modifier à la main.\n'
    for (vv,ty,lamps,t,_),g in by[v]:
        n0=g['models'][0][0]; out+=f'\n[[appareil]]\nnom = {q(n0)}\nmarque = {q(v)}\ntype = "{ty}"\nlumieres = {q(list(lamps))}\n'
        if g['pl']: out+=f"places = {json.dumps(g['pl'])}\n"
        out+='modele = [\n'
        for n,o in g['models']:
            tot+=1; out+=f"  {{ vid = 0x{o['vid']:04X}, pid = 0x{o['pid']:04X}"
            if n!=n0: out+=f', nom = {q(n)}'
            if o['iface']>=0: out+=f", interface = {o['iface']}"
            if o['page']>0: out+=f", page = 0x{o['page']:04X}"
            if o['usage']>0: out+=f", usage = 0x{o['usage']:04X}"
            out+=' },\n'
        out+=']\n\n'+t
        o=g['models'][0][1]; ref.append(f"= {o['vid']:04x}:{o['pid']:04x}:{o['iface']}:{max(o['page'],0):x}:{max(o['usage'],0):x}")
        for nm,ms in [('ouverture',g['op']),('image',g['frames'][0]),('image',g['frames'][1]),('fermeture',g['cl'])]:
            ref.append('# '+nm)
            for m in ms:
                h=m[2]; L_=len(h)//2
                while h.endswith('00') and len(h)>2:h=h[:-2]
                ref.append(f'{m[0]} {L_} {h}')
    open(P+f'pilotes/{fn}.toml','w').write(out); files.append(fn)
files.append('enceintes-micros')   # écrit à la main
open(P+'tests/reference/marques.txt','w').write('\n'.join(ref)+'\n')
open(P+'src/drivers/integres.rs','w').write('// Généré : liste des fichiers de pilotes livrés.\nconst BUILTIN: &[(&str, &str)] = &[\n'+''.join(f'    ("{f}", include_str!("../../pilotes/{f}.toml")),\n' for f in files)+'];\n')
print(tot,'modeles',len(groups),'groupes',len(files),'marques'); print({v:sum(len(g['models']) for k,g in x) for v,x in by.items()})
