import json,glob,collections
L=collections.defaultdict(dict); fail=collections.Counter(); fin={}; garde={}; bad=0; allf=[]
for f in glob.glob('/tmp/h3/o_*.jsonl'):
    for l in open(f,errors='replace'):
        try:o=json.loads(l)
        except Exception: bad+=1; continue
        if 'garde' in o: garde[(o['i'],o['n'],o['var'])]=o['garde'][1]; continue
        if 'fin' in o: fin[(o['i'],o['n'],o['var'])]=o['fin'][1]; continue
        if 'echec' in o: fail[o['echec']]+=1; allf.append((o['echec'],o['det'])); continue
        L[(o['i'],o['n'])][o['var']]=o
def key(o): return [[s[0],[[m[0],m[2]] for m in s[1]]] for s in o['steps']]
def infer(o):
    st=o['steps']; F={}
    for n,m in st: F.setdefault(n,[]).append(m)
    if 'code' not in F: return None,'pas de mode direct'
    fl=o['flags']
    if fl&(1<<9): return None,'enregistre automatiquement'
    op=F['ouverture'][0]+F['mode'][0]; n0,n1=F['noir']
    strip=lambda ms:[(k,h) for k,p,h in ms]
    if strip(n0)!=strip(n1): return None,'image variable'
    if not n0: return None,'image vide'
    codes=F['code']; N=len(n0)
    if any(len(c)!=N for c in codes): return None,'nombre de messages variable'
    msgs=[]
    for j in range(N):
        k,p,h=n0[j]; b0=bytes.fromhex(h); bs=[bytes.fromhex(c[j][2]) for c in codes]
        if k=='o': return None,'envoi special'
        if any(len(x)!=len(b0) for x in bs): return None,'taille variable'
        pos={};odd=[]
        for a in range(len(b0)):
            v=[x[a] for x in bs]
            if all(x==b0[a] for x in v): continue
            if b0[a]==0 and all(x in(0,255) for x in v):
                pos[a]=sum((x==255)<<i for i,x in enumerate(v))-1
            else: odd.append(a)
        msgs.append(dict(k=k,b=b0,pos=pos,odd=odd,p=max([p]+[c[j][1] for c in codes])))
    # sommes de controle
    for j,m in enumerate(msgs):
        if m['odd']:
            fr=[bytes.fromhex(c[j][2]) for c in codes+F['image']]
            ok=None; o_=m['odd']
            if o_[-1]-o_[0]<=1:
                at=o_[0]
                for de in range(0,8):
                    for a in ([at-1] if at>8 else [])+[len(m['b'])-1,at-2]:
                        if a<=de or de<=at<=a: continue
                        if all(sum(f[de:a+1])&255==f[at] for f in fr) : ok=('somme8',at,de,a)
                        if at+1<len(m['b']) and all(sum(f[de:a+1])&65535==f[at]|f[at+1]<<8 for f in fr): ok=('somme16',at,de,a)
                        x=lambda f:__import__('functools').reduce(lambda p,q:p^q,f[de:a+1])
                        if not ok and all(x(f)==f[at] for f in fr): ok=('xor',at,de,a)
                        if ok:break
                    if ok:break
            if not ok: return None,'octets non lineaires'
            m['sum']=ok
    # verification sur les deux images et le blanc
    nl=len(o['leds'])
    def col(i): return ((i*37+11)&255,(i*91+5)&255,(i*151+200)&255)
    for s,img in enumerate(F['image']+F['blanc']):
        if len(img)!=N: return None,'nombre de messages variable'
        for m,x in zip(msgs,img):
            b=bytearray(m['b'])
            for a,i in m['pos'].items(): b[a]=255 if s==2 else col(i//3+s*1000)[i%3]
            if 'sum' in m:
                t,at,de,a=m['sum']; q=b[de:a+1]
                if t=='somme8': b[at]=sum(q)&255
                elif t=='xor': b[at]=__import__('functools').reduce(lambda p,q:p^q,q)
                else: b[at:at+2]=(sum(q)&65535).to_bytes(2,'little')
            if bytes(b).hex()!=x[2]: return None,'verification echouee'
    if max(max(m['pos'].values(),default=0) for m in msgs)//3>=nl: return None,'lumieres hors liste'
    return dict(open=op,msgs=msgs),None
NO={0:'carte mere',1:'memoire',2:'carte graphique',3:'refroidissement',14:'stockage'}
def results():
    why=collections.Counter(); ok=[];ex=collections.defaultdict(list)
    for k,v in sorted(L.items()):
        vs=[x for x in (0,1,2) if x in v] if 0 in v else [x for x in(3,4) if x in v]
        if not vs: why['ligne perdue']+=1; continue
        o=v[vs[0]]
        if o['vid'] in(0x1532,0x046D): why['deja gere']+=1; continue
        if o['type'] in NO: r,w=None,'exclu : '+NO[o['type']]
        else:
            r,w=infer(o)
            same=len(vs)>=2 and all(key(v[x])==key(o) for x in vs)
            if r and not same: r,w=None,'depend des reponses'+(' (une seule)' if len(vs)<2 else '')
        why[w]+=1; ex[w].append(o['name'])
        if r:
            fs=[fin.get(k+(x,)) for x in vs]; fs=[f for f in fs if f is not None]
            r['close']=fs[0] if fs and all([m[::2] for m in f]==[m[::2] for m in fs[0]] for f in fs) else []
            sv=[garde[k+(x,)][-1][2] for x in vs if garde.get(k+(x,))]
            sent=[m[2] for m in r['open']+r['close']]+[m['b'].hex() for m in r['msgs']]
            sig=lambda h:h[:8]
            if set(map(sig,sv))&set(map(sig,sent)): r=None; why[w]-=1; ex[w].pop(); why['envoie une commande d enregistrement']+=1; ex['envoie une commande d enregistrement'].append(o['name']); continue
            r['save']=bool(sv); ok.append((o,r))
    return ok,why,ex
if __name__=='__main__':
    ok,why,ex=results()
    print(len(L),'controleurs; illisibles',bad,'echecs',dict(fail))
    for w,n in why.most_common(): print(n,w,sorted(set(ex[w]))[:14])
    print(collections.Counter(a[0]['type'] for a in ok)); print('fermetures',sum(1 for a in ok if a[1]['close']))
