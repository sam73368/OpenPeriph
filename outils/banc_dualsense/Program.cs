// Fait écrire au vrai code de ZerkSense5 (MIT, florinp93) ce qu'il enverrait. Voir outils/banc_dualsense/.
using System.Reflection; using ZerkSense5;
static class P {
 static string Hex(ReadOnlySpan<byte> b)=>Convert.ToHexString(b).ToLower();
 static void Main(){
  var o=new StreamWriter(Console.OpenStandardOutput()); 
  o.WriteLine("# gachettes : genre debut fin force force_fin frequence octets");
  foreach (var t in new[]{TriggerEffectType.Off,TriggerEffectType.Resistance,TriggerEffectType.Slope,TriggerEffectType.Weapon,TriggerEffectType.Bow,TriggerEffectType.Vibration})
   foreach (var (a,b,s,e,f) in new[]{(0,9,1,8,1),(2,6,5,8,30),(3,5,8,1,255),(9,9,4,4,10),(1,8,2,7,60),(7,3,8,8,5)})
    o.WriteLine($"g {(int)t} {a} {b} {s} {e} {f} {Hex(new TriggerEffect{Type=t,Start=a,End=b,Strength=s,EndStrength=e,Frequency=f}.Encode())}");
  o.WriteLine("# dsx : mode valeurs octets");
  var eff=typeof(DsxServer).GetMethod("Effect",BindingFlags.NonPublic|BindingFlags.Static)!; var mt=typeof(DsxServer).GetNestedType("Mode",BindingFlags.NonPublic)!;
  for(int m=0;m<19;m++) foreach (var v in new[]{new[]{2,5,4,3,10,20,1},new[]{1,8,7,2,3,1,0},new int[0]})
    o.WriteLine($"d {m} {(v.Length==0?"-":string.Join(",",v))} {Hex(((TriggerEffect)eff.Invoke(null,[Enum.ToObject(mt,m),v])!).Encode())}");
  o.WriteLine("# messages Bluetooth : état puis message complet");
  var r=new Random(5); byte seq=0;
  for(int i=0;i<6;i++){ var s=new StateData(); r.NextBytes(s.Bytes); var p=s.ToReport31(); p[1]=(byte)((p[1]&15)|(seq<<4)); seq++; Crc.FillOutput(p); o.WriteLine($"b {Hex(s.Bytes)} {Hex(p)}"); }
  var cfg=new Config(); var ab=new AudioBridge(cfg);
  for(int i=0;i<3;i++){ var h=new byte[128]; r.NextBytes(h); var p=ab.HapticsReport(h,true); p[1]=(byte)((p[1]&15)|(seq<<4)); seq++; Crc.FillOutput(p); o.WriteLine($"v {Hex(h)} {Hex(p)}"); }
  o.WriteLine("# boutons : état lu, masque");
  var rnd=new Random(9);
  for(int i=0;i<60;i++){ var s=new byte[63]; rnd.NextBytes(s); if(i%3==0) s[32]|=0x80; if(i%2==0) s[36]|=0x80; s[7]=(byte)(s[7]&0xF0|i%9);
    ulong m=Pad.Read(s), c=((ulong)rnd.NextInt64())&0x7FFFFFFFFF&((ulong)rnd.NextInt64()); var t=(byte[])s.Clone(); Pad.Clear(t,c); var q=(byte[])s.Clone(); Pad.Press(q,c&0x7f801fffff,100,200);
    o.WriteLine($"l {Hex(s)} {m:x} {c:x} {Hex(t)} {Hex(q)}"); }
  o.WriteLine("# vibrations : réglages (force grave seuil douceur chocs complet) puis un échantillon sur 40");
  foreach (var (a,b,c,d,h,fr) in new[]{(100,120,5,80,false,false),(200,60,0,200,false,false),(100,120,5,80,true,false),(100,120,5,80,false,true)}){
   var k=new Config{AudioHapticsIntensity=a,AudioHapticsCutoff=b,AudioHapticsGate=c,AudioHapticsSmoothness=d,AudioHapticsHitsOnly=h,AudioHapticsFullRange=fr};
   var mix=new HapticsMixer(k,()=>null,new AudioBridge(k)); var ah=new AudioHaptics(k,mix){Enabled=true};
   var res=new List<float>(); int n=0;
   for(int blk=0;blk<100;blk++){ var x=new float[960]; for(int i=0;i<480;i++,n++){ double t=n/48000.0; double beat=Math.Exp(-(t*4%1)*8); x[i*2]=(float)(Math.Sin(t*2*Math.PI*55)*0.3*beat+Math.Sin(t*2*Math.PI*700)*0.05); x[i*2+1]=(float)(Math.Sin(t*2*Math.PI*90)*0.1); }
     ah.Feed(x); var l=new float[30]; var rr=new float[30]; ah.Render(l,rr); for(int i=0;i<30;i++){res.Add(l[i]);res.Add(rr[i]);} }
   var sb=new System.Text.StringBuilder(); for(int i=0;i<res.Count/2;i+=40) sb.Append($" {res[i*2].ToString("F4",System.Globalization.CultureInfo.InvariantCulture)}:{res[i*2+1].ToString("F4",System.Globalization.CultureInfo.InvariantCulture)}");
   o.WriteLine($"h {a} {b} {c} {d} {(h?1:0)} {(fr?1:0)}{sb}"); }
  o.WriteLine("# gyroscope : calibrage, axe, inverse, mode, puis somme des mouvements et stick tous les 25 messages");
  foreach (var mode in new[]{GyroMode.Mouse,GyroMode.Stick}) foreach (var ax in Enum.GetValues<GyroAxis>()) foreach (var inv in new[]{false,true}){
   int X=0,Y=0; var g=new GyroAim(new Config{GyroMode=mode,GyroAxis=ax,GyroInvertY=inv},(a,b)=>{X+=a;Y+=b;}); var fc=new Cal(); g.Reset(fc); var sb=new System.Text.StringBuilder(); var gr=new Random(3);
   for(uint i=0;i<300;i++){ var s=new byte[63]; s[0]=s[1]=s[2]=s[3]=128; s[32]=s[36]=0x80; void W(int o2,int v){s[o2]=(byte)v;s[o2+1]=(byte)(v>>8);} W(15,(int)(900*Math.Sin(i/20.0))); W(17,(int)(1500*Math.Cos(i/33.0))); W(19,(int)(700*Math.Sin(i/11.0))); W(25,8192); uint st=i*12000; s[27]=(byte)st;s[28]=(byte)(st>>8);s[29]=(byte)(st>>16);s[30]=(byte)(st>>24);
     g.Process(s,0,fc); if(i%25==24) sb.Append($" {X},{Y},{s[2]},{s[3]}"); }
   o.WriteLine($"y {Hex(Cal.C)} {(int)ax} {(inv?1:0)} {(int)mode}{sb}"); }
  o.Flush(); Environment.Exit(0);
 }
 sealed class Cal:IController{ public static byte[] C=Mk(); static byte[] Mk(){ var b=new byte[40]; int[] v={12,-7,3,8900,-8850,8700,-8760,8910,-8890,540,540}; for(int i=0;i<v.Length;i++){b[i*2]=(byte)v[i];b[i*2+1]=(byte)(v[i]>>8);} return b; }
  public event Action<byte[],int>? InputReport{add{}remove{}} public byte[]? GetFeatureLive(byte id)=>C; public byte[]? GetFeatureCached(byte id)=>C; public bool SetFeature(byte id,ReadOnlySpan<byte> b)=>true; public void SendState(byte[] r){} public void SendAudio(byte[] r){} }
}
