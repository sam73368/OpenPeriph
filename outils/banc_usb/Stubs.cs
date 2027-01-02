// Juste assez pour compiler les fichiers de ZerkSense5 sans Windows ni Opus.
namespace Concentus.Enums { enum OpusApplication { OPUS_APPLICATION_RESTRICTED_LOWDELAY } enum OpusFramesize { OPUS_FRAMESIZE_10_MS } }
namespace Concentus {
  using Enums;
  interface IOpusEncoder { OpusFramesize ExpertFrameDuration{set;} int Bitrate{set;} bool UseVBR{set;} int Complexity{set;} int Encode(float[] a,int n,byte[] o,int l); }
  interface IOpusDecoder { int Decode(ReadOnlySpan<byte> a,short[] o,int n,bool f); }
  sealed class Nul:IOpusEncoder,IOpusDecoder { public OpusFramesize ExpertFrameDuration{set{}} public int Bitrate{set{}} public bool UseVBR{set{}} public int Complexity{set{}} public int Encode(float[] a,int n,byte[] o,int l)=>0; public int Decode(ReadOnlySpan<byte> a,short[] o,int n,bool f)=>0; }
  static class OpusCodecFactory { public static IOpusEncoder CreateEncoder(int a,int b,OpusApplication c)=>new Nul(); public static IOpusDecoder CreateDecoder(int a,int b)=>new Nul(); }
}
namespace ZerkSense5 {
  static class Log { public static void Info(string s){} public static void Warn(string s){} public static void Error(string s){} }
  sealed class Now0 { public int TriggerReduce; public float HapticsGain=1; }
  sealed class Config { public Now0 Now=new(); public int PacketMode,AudioBufferLength=48,SpeakerSelect,MicSelect,SpeakerGain; public bool LockVolume; }
  sealed class HapticsMixer { public void MixHostFrame(float[] f){} }
  sealed class DualSenseUsb:IController { public void PushSpeaker(float a,float b){} public event Action<byte[],int>? InputReport; public byte[]? GetFeatureLive(byte id)=>null; public byte[]? GetFeatureCached(byte id)=>null; public bool SetFeature(byte id,ReadOnlySpan<byte> b)=>true; public void SendState(byte[] r){} public void SendAudio(byte[] r){} }
}
