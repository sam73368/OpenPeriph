
namespace ZerkSense5;
static class Log { public static void Info(string s){} public static void Warn(string s){} public static void Error(string s){} }
enum MouseButton { Left, Right, Middle, Back, Forward }
static class NativeInput {
  public const int WheelDelta = 120; public static List<string> L = new();
  public static void KeyDown(int k)=>L.Add($"k{k:x2}+"); public static void KeyUp(int k)=>L.Add($"k{k:x2}-");
  public static void Mouse(MouseButton b, bool d)=>L.Add($"s{(int)b+1}{(d?"+":"-")}"); public static void Wheel(int n)=>L.Add($"m{n/120}");
  public static void MoveMouse(int x,int y){ if(x!=0||y!=0) L.Add($"b{x},{y}"); } public static string KeyName(int k)=>""; }
enum PowerState { Discharging = 0, Charging = 1, Full = 2, Error = 15 }
sealed record ControllerStatus(bool IsEdge,int BatteryPercent,PowerState Power,bool Headphones,bool HeadsetMic,bool MicMuted,int ReportRate,bool Wired=false);
static class LoopbackCapture { public const int SampleRate = 48000; }
sealed class Now0 {
  public Config C=null!; 
  public TriggerEffect? TriggerL=>C.TriggerL; public TriggerEffect? TriggerR=>C.TriggerR; public bool GlobalTriggers=>true; public int TriggerReduce=>C.TriggerReduce;
  public GyroMode GyroMode=>C.GyroMode; public double GyroSensitivity=>C.GyroSensitivity; public bool TouchpadMouse=>C.TouchpadMouse; public List<ButtonBinding> Bindings=>C.Bindings;
  public int AudioHapticsSmoothness=>C.AudioHapticsSmoothness; public int AudioHapticsGate=>C.AudioHapticsGate; public int AudioHapticsIntensity=>C.AudioHapticsIntensity; public bool AudioHapticsHitsOnly=>C.AudioHapticsHitsOnly; public bool AudioHapticsFullRange=>C.AudioHapticsFullRange; public int AudioHapticsCutoff=>C.AudioHapticsCutoff;
  public int RumbleStyle=>C.RumbleStyle; public int RumbleStrength=>C.RumbleStrength; }
sealed class Config { public Config(){Now=new Now0{C=this};} public Now0 Now;
  public int PacketMode, AudioBufferLength=48, TriggerKick, TriggerReduce; public TriggerEffect? TriggerL, TriggerR; public bool DsxMods=true; public int DsxPort=6970;
  public bool TouchpadMouse, TouchpadTapToClick=true, TouchpadRightClickZone=true; public int TouchpadSpeed=5; public List<ButtonBinding> Bindings=new();
  public GyroMode GyroMode; public GyroActivation GyroActivation=GyroActivation.Always; public PadButton GyroButton=PadButton.L2; public GyroAxis GyroAxis; public int GyroSensitivity=15; public bool GyroInvertY;
  public int AudioHapticsIntensity=100, AudioHapticsCutoff=120, AudioHapticsGate=5, AudioHapticsSmoothness=80; public bool AudioHapticsHitsOnly, AudioHapticsFullRange; public int RumbleStyle, RumbleStrength=100; public int MicSelect; }
sealed class AudioBridge { const int SampleSize=64; readonly Config _cfg; byte _packetCounter; bool MicEnabled=>false; public HapticsMixer? Mixer; public AudioBridge(Config c){_cfg=c;}
    byte[] HapticsOnly(byte[] haptics, bool doubleFrame)
    {
        var pkt = new byte[142];
        pkt[0] = 0x32;
        pkt[2] = 0x11 | 1 << 7;
        pkt[3] = 4;
        pkt[4] = (byte)(MicEnabled ? 0b01100111 : 0b01100110);
        byte bl = (byte)_cfg.AudioBufferLength;
        pkt[5] = pkt[6] = bl;
        pkt[7] = _packetCounter++;
        if (doubleFrame) _packetCounter++;
        pkt[8] = (byte)(0x12 | (doubleFrame ? 1 : 0) << 6 | 1 << 7);
        pkt[9] = SampleSize;
        haptics.CopyTo(pkt, 10);
        return pkt;
    }

  public byte[] HapticsReport(byte[] h,bool d)=>HapticsOnly(h,d); }
