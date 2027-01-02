// Fait répondre le vrai serveur USB/IP de ZerkSense5 (MIT, florinp93) à un client, et note chaque octet.
// Compiler avec UsbIpServer.cs, UsbDescriptors.cs, VirtualDualSense.cs, VirtualDualShock4.cs,
// VirtualXbox360.cs, StateData.cs, AudioBridge.cs et Controller.cs (l'interface IController).
using System.Buffers.Binary; using System.Net.Sockets; using System.Reflection; using ZerkSense5;
static class P {
 static string Hex(ReadOnlySpan<byte> b)=>b.Length==0?"-":Convert.ToHexString(b).ToLower();
 static StreamWriter o=new(Console.OpenStandardOutput());
 static byte[] Body(byte[] r)=>r[0]==0x31?r[3..66]:r[4..67];
 static void Main(){
  var rnd=new Random(7);
  foreach (var (nom,mk) in new (string,Func<Pad,IUsbDevice>)[]{
    ("dualsense",p=>new VirtualDualSense(p,new AudioBridge(new Config(),()=>p),new Config(),s=>p.Note("j "+Hex(s.Bytes)))),
    ("dualshock4",p=>{var d=new VirtualDualShock4(p); d.Rumble+=(a,b)=>p.Note($"m {a} {b}"); d.Lightbar+=(r,g,b)=>p.Note($"c {r} {g} {b}"); return d;}),
    ("xbox360",p=>{var d=new VirtualXbox360(p); d.Rumble+=(a,b)=>p.Note($"m {a} {b}"); d.PlayerChanged+=n=>p.Note($"n {n}"); return d;})}){
   var pad=new Pad(); var srv=new UsbIpServer(3399); srv.Device=mk(pad); srv.Start();
   o.WriteLine($"appareil {nom}");
   var c=new TcpClient("127.0.0.1",3399); var st=c.GetStream(); st.Write(Convert.FromHexString("0111800500000000")); o.WriteLine($"liste {Hex(All(st))}");
   c=new TcpClient("127.0.0.1",3399){NoDelay=true}; st=c.GetStream(); var imp=new byte[40]; imp[0]=1;imp[1]=0x11;imp[2]=0x80;imp[3]=3; System.Text.Encoding.ASCII.GetBytes("1-1").CopyTo(imp,8); st.Write(imp); var r=new byte[320]; st.ReadExactly(r); o.WriteLine($"branche {Hex(r)}");
   uint seq=0;
   void Ctl(string setup,string data="",int len=4096){ var s=Convert.FromHexString(setup); var d=Convert.FromHexString(data); bool i=(s[0]&0x80)!=0; if(!i) len=d.Length; var (a,b)=Submit(st,++seq,0,i,len,d,s); pad.Attend(); o.WriteLine($"q {setup} {Hex(d)} {len} {a} {Hex(b)}"); foreach(var n in pad.Prends()) o.WriteLine(n); }
   Ctl("80060001000012000000".Substring(0,16)); Ctl("8006000200000900"); Ctl("800600020000ff00",len:9); Ctl("800600020000ff00"); for(int i=0;i<6;i++) Ctl($"80060{i:x}03090aff00".Insert(4,"").Length==16?$"8006{i:x2}030904ff00":"8006000309040000"); Ctl("8006000600000a00"); Ctl("80060ff00000ff00".Substring(0,16));
   Ctl("0005010000000000"); Ctl("0009010000000000"); Ctl("8008000000000100"); Ctl("8000000000000200"); Ctl("8100000000000200"); Ctl("8200000081000200"); Ctl("810a000001000100"); Ctl("0201000081000000");
   foreach (var itf in new[]{0,3}) { Ctl($"81060022{itf:x2}00ff0f"); Ctl($"81060021{itf:x2}00ff00"); foreach (var f in new[]{"01","02","03","05","08","09","12","20","81","a3","22"}) Ctl($"a101{f}03{itf:x2}004000"); Ctl($"a1010101{itf:x2}004000"); Ctl($"210a0000{itf:x2}000000"); Ctl($"a1020000{itf:x2}000100"); Ctl($"a1030000{itf:x2}000100"); Ctl($"210b0100{itf:x2}000000"); }
   Ctl("c0010000000014000".Substring(0,16)); Ctl("c101000100001400"); Ctl("a101000100001400");
   if (nom=="dualsense") {
    foreach (var e in new[]{"2","5","3"}) foreach (var q in new[]{"81","82","83","84","85"}) { Ctl($"a1{q}000200{e.PadLeft(2,'0')}0200"); } Ctl("a181000100020100"); Ctl("a181000100050100");
    Ctl("2101000200020200","00f0"); Ctl("a181000200020200"); Ctl("2101000200050200","0010"); Ctl("2101000100020100","01"); Ctl("a181000100020100"); Ctl("2101000100050100","01"); Ctl("2101000100050100","00"); Ctl("2101000100020100","00"); Ctl("2101000100020100",""); Ctl("2101000200020200","01"); Ctl("2101000300020100","01");
    Ctl("2201000181000300","80bb00"); Ctl("a281000181000300"); Ctl("010b010001000000"); Ctl("810a000001000100"); Ctl("010b000001000000"); Ctl("010b010007000000");
    var rep=new byte[48]; rnd.NextBytes(rep); rep[0]=2; Ctl("2109020203003000",Hex(rep)); Ctl("210980030300400000".Substring(0,16),"8001020304"); Ctl("2109080303000500","0801020304"); Ctl("2109600303000500","6001020304");
   } else { Ctl("2109050200002000","05ff0400506010203000000000000000"); }
   o.WriteLine("# états de la manette, puis ce que lit Windows");
   for(int i=0;i<40;i++){ var s=new byte[63]; rnd.NextBytes(s); if(i%3==0) s[32]|=0x80; s[7]=(byte)(s[7]&0xF0|i%9); var b=new byte[78]; b[0]=0x31; s.CopyTo(b,2); int ep=nom=="xbox360"?1:4;
     if(i%2==0){ Send(st,++seq,(uint)ep,true,64,[],new byte[8]); Thread.Sleep(3); pad.Emet(b); } else { pad.Emet(new byte[78]{0x31,0,1,2,3,4,5,6,7,8,9,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0}); pad.Emet(b); Send(st,++seq,(uint)ep,true,64,[],new byte[8]); }
     var (a,d)=Recv(st,true); o.WriteLine($"e {Hex(s)} {(i%2)} {Hex(d)}"); foreach(var n in pad.Prends()) o.WriteLine(n); }
   o.WriteLine("# messages des jeux");
   foreach (var (ep,m) in nom=="xbox360"?new[]{(2,"000800c864000000"),(2,"000800000000"),(2,"010306"),(2,"010303"),(2,"01030a"),(2,"0008"),(1,"000800ffff000000")}:nom=="dualshock4"?new[]{(3,"05070000647f112233000000"),(3,"0501000064320000000000"),(3,"05020000ffff1122330000"),(3,"05020000ffff1122340000"),(3,"0407"),(2,"05070000ffff112233000000")}:new[]{(3,"02"+new string('a',94)),(3,"02ff"),(3,"03ffff"),(2,"02ffff")}){
     var d=Convert.FromHexString(m); var (a,_)=Submit(st,++seq,(uint)ep,false,d.Length,d,new byte[8]); pad.Attend(); o.WriteLine($"s {ep} {m} {a}"); foreach(var n in pad.Prends()) o.WriteLine(n); }
   c.Close(); Thread.Sleep(200); pad.Prends(); srv.Dispose(); Thread.Sleep(100);
  }
  o.WriteLine("appareil son");
  var cfg=new Config(); foreach (var (casque,micro) in new[]{(false,false),(true,false),(false,true),(true,true)}){ var ab=new AudioBridge(cfg,()=>null){HeadsetPlugged=casque,MicActive=micro}; var dbl=typeof(AudioBridge).GetMethod("Double",BindingFlags.NonPublic|BindingFlags.Instance)!;
   for(int i=0;i<2;i++){ var h=new byte[128]; var s=new byte[400]; rnd.NextBytes(h); rnd.NextBytes(s); o.WriteLine($"p {(casque?1:0)} {(micro?1:0)} {i} {Hex(h)} {Hex(s)} {Hex((byte[])dbl.Invoke(ab,[h,s])!)}"); }
   var h2=new byte[128]; rnd.NextBytes(h2); o.WriteLine($"v {(micro?1:0)} {Hex(h2)} {Hex(new AudioBridge(cfg,()=>null){MicActive=micro}.HapticsReport(h2,true))}"); o.WriteLine($"u {(micro?1:0)} {Hex(ab.MicStatusReport())}"); }
  foreach (var (p,q) in new[]{(16,1),(16,15)}){ var rs=new LinearResampler(p,q); var l=new List<string>(); for(int i=0;i<100;i++) rs.Push((float)Math.Sin(i*0.3),(float)Math.Cos(i*0.11),(a,b)=>l.Add($"{a.ToString("F5",System.Globalization.CultureInfo.InvariantCulture)}:{b.ToString("F5",System.Globalization.CultureInfo.InvariantCulture)}")); o.WriteLine($"r {p} {q} {string.Join(" ",l)}"); }
  o.Flush(); Environment.Exit(0);
 }
 static byte[] All(NetworkStream s){ var m=new MemoryStream(); s.CopyTo(m); return m.ToArray(); }
 static void Send(NetworkStream s,uint seq,uint ep,bool i,int len,byte[] d,byte[] setup){ var h=new byte[48]; void W(int o2,uint v)=>BinaryPrimitives.WriteUInt32BigEndian(h.AsSpan(o2),v); W(0,1);W(4,seq);W(8,0x10001);W(12,i?1u:0);W(16,ep);W(24,(uint)len);W(32,0xFFFFFFFF); setup.CopyTo(h,40); s.Write([..h,..d]); }
 static (int,byte[]) Recv(NetworkStream s,bool i){ var h=new byte[48]; s.ReadExactly(h); uint n=BinaryPrimitives.ReadUInt32BigEndian(h.AsSpan(24)); int a=BinaryPrimitives.ReadInt32BigEndian(h.AsSpan(20)); var b=new byte[i?n:0]; s.ReadExactly(b); return (a,b); }
 static (int,byte[]) Submit(NetworkStream s,uint seq,uint ep,bool i,int len,byte[] d,byte[] setup){ Send(s,seq,ep,i,len,d,setup); return Recv(s,i); }
 sealed class Pad:IController {
  readonly List<string> l=new(); public event Action<byte[],int>? InputReport;
  public void Note(string s){ lock(l) l.Add(s); } public void Attend()=>Thread.Sleep(2); public string[] Prends(){ lock(l){ var a=l.ToArray(); l.Clear(); return a; } }
  public void Emet(byte[] b)=>InputReport?.Invoke(b,78);
  public static byte[]? F(byte id){ if(id is not (5 or 9 or 0x20 or 0x22)) return null; var b=new byte[63]; for(int i=0;i<63;i++) b[i]=(byte)(id*7+i*3); return b; }
  public byte[]? GetFeatureLive(byte id)=>F(id); public byte[]? GetFeatureCached(byte id)=>F(id); public bool SetFeature(byte id,ReadOnlySpan<byte> b)=>false;
  public void SendState(byte[] r)=>Note(r[0]==0x32&&r[2]==0x91?$"o {(r[4]&1)}":"t "+Hex(Body(r))); public void SendAudio(byte[] r){} }
}
