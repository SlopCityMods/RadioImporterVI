// Reads GTA V radio stations with the CodeWalker already on this PC (CodeWalker.Core.dll is loaded from its folder, nothing of it is included here).
// gtav <CodeWalker folder> <GTA V folder> <titles.txt> [<RADIO_xx> <out folder>]...
using System; using System.IO; using System.Linq; using System.Text; using System.Reflection; using System.Collections.Generic; using CodeWalker.GameFiles;
static class P {
  static string game;
  static int Main(string[] a) {
    AppDomain.CurrentDomain.AssemblyResolve += (s, e) => { var p = Path.Combine(a[0], new AssemblyName(e.Name).Name + ".dll"); return File.Exists(p) ? Assembly.LoadFrom(p) : null; };
    Console.OutputEncoding = new UTF8Encoding(false);
    try { game = a[1]; return Run(a); } catch (Exception e) { while (e.InnerException != null) e = e.InnerException; Console.Error.WriteLine(e.GetType().Name + ": " + e.Message); return 1; }
  }
  static void Open() {
    // CodeWalker looks for GTA5.exe; the Enhanced edition's has another name, so it gets a temporary copy to read (it is never started)
    if (File.Exists(Path.Combine(game, "GTA5.exe"))) { Load(game); return; }
    var t = Path.Combine(Path.GetTempPath(), "gtav-" + Guid.NewGuid().ToString("N")); Directory.CreateDirectory(t);
    try { File.Copy(Path.Combine(game, "GTA5_Enhanced.exe"), Path.Combine(t, "GTA5.exe")); Load(t); } finally { try { File.Delete(Path.Combine(t, "GTA5.exe")); Directory.Delete(t); } catch { } }
  }
  static void Load(string dir) {   // later versions of CodeWalker have one more parameter
    var m = typeof(GTA5Keys).GetMethods().Where(x => x.Name == "LoadFromPath").OrderBy(x => x.GetParameters().Length).First();
    m.Invoke(null, m.GetParameters().Select((p, i) => i == 0 ? (object)dir : p.ParameterType == typeof(bool) ? (object)false : null).ToArray());
  }
  static RpfFile Rpf(string rel) { var r = new RpfFile(Path.Combine(game, rel), rel); string err = null; r.ScanStructure(m => { }, m => err = m); if (r.AllEntries == null) throw new Exception(rel + ": " + (err ?? "could not be opened")); return r; }
  static IEnumerable<RpfFile> All(RpfFile r) { yield return r; if (r.Children != null) foreach (var c in r.Children) foreach (var x in All(c)) yield return x; }
  static int Run(string[] a) {
    Open(); int bad = 0; System.Threading.Tasks.Parallel.For(0, 1 + (a.Length - 3) / 2, i => { if ((i == 0 ? Titles(a[2]) : Station(a[1 + i * 2], a[2 + i * 2])) != 0) System.Threading.Interlocked.Increment(ref bad); }); return bad;
  }
  // The sheets with the stations' logos: width, height, 1 or 3 (kind of BC compression), then the biggest picture as it is stored.
  static void Logos(RpfFile r, string o) {
    foreach (var e in r.AllEntries.OfType<RpfResourceFileEntry>().Where(x => x.NameLower == "hud.ytd")) {
      var b = r.ExtractFile(e); if (b == null) continue;
      foreach (var want in new[] { "gtav_radio_stations_texture_512", "gta_radio_stations_texture02_512" }) { int w = 0, h = 0, k = 0; byte[] d = null;
        if (e.Version == 5) {   // the Enhanced edition, which CodeWalker may not know
          Func<int, int> at = p => (int)(BitConverter.ToInt64(b, p) & 0xFFFFFFF); int list = at(0x30), n = BitConverter.ToUInt16(b, 0x28);
          for (int i = 0; i < n; i++) { int t = at(list + i * 8), s = at(t + 0x28), z = s; while (b[z] != 0) z++; if (Encoding.ASCII.GetString(b, s, z - s).ToLower() != want) continue;
            w = BitConverter.ToUInt16(b, t + 0x18); h = BitConverter.ToUInt16(b, t + 0x1A); k = b[t + 0x1F] == 0x47 ? 1 : b[t + 0x1F] == 0x4D ? 3 : 0; d = new byte[w * h / (k == 1 ? 2 : 1)]; Buffer.BlockCopy(b, e.SystemSize + at(t + 0x38), d, 0, d.Length); break; }
        } else {
          var y = new YtdFile(); y.Load(b, e); var t = y.TextureDict.Textures.data_items.FirstOrDefault(x => x.Name.ToLower() == want); if (t == null) continue;
          var f = t.Format.ToString(); w = t.Width; h = t.Height; k = f.EndsWith("DXT1") ? 1 : f.EndsWith("DXT5") || f.EndsWith("DXT3") ? 3 : 0; d = t.Data.FullData; }
        if (k == 0 || d == null) continue;
        using (var x = new BinaryWriter(File.Create(o + "." + want))) { x.Write(w); x.Write(h); x.Write(k); x.Write(d); } } }
  }
  static int Titles(string o) {
    var d = new SortedDictionary<uint, string>(); int n = 0;
    foreach (var rel in new[] { "x64b.rpf", @"update\update.rpf", @"update\update2.rpf" }) { if (!File.Exists(Path.Combine(game, rel))) continue;
      foreach (var r in All(Rpf(rel))) { if (r.AllEntries == null) continue;
        if (r.NameLower == "scaleform_generic.rpf") try { Logos(r, o); } catch (Exception e) { Console.Error.WriteLine("logos: " + e.Message); }   // later archives replace earlier ones
        foreach (var e in r.AllEntries.OfType<RpfFileEntry>().Where(x => x.NameLower == "trackid.gxt2" && x.Path.ToLower().Contains("american"))) { var b = r.ExtractFile(e); if (b == null) continue; var g = new Gxt2File(); g.Load(b, e); foreach (var t in g.TextEntries) d[t.Hash] = t.Text; n++; } } }
    File.WriteAllLines(o, d.Select(x => x.Key.ToString("X8") + "\t" + (x.Value ?? "").Replace("\r", " ").Replace("\n", " ").Replace("\t", " ")), new UTF8Encoding(false)); Console.WriteLine(n + " text files, " + d.Count + " texts"); return n > 0 ? 0 : 1;
  }
  const int Mp3 = 7;
  static void Add(List<string> ix, string dir, string name, string side, string file, byte[] data, int rate, long samples) { File.WriteAllBytes(Path.Combine(dir, file), data); ix.Add(string.Join("\t", "sound", name, side, file, rate, samples)); }
  static void Marks(List<string> ix, string name, AwcStream s) { if (s.MarkersChunk != null) foreach (var k in s.MarkersChunk.Markers) if (k.Name.Hash == 0xA6D93246) ix.Add(string.Join("\t", "song", name, (uint)BitConverter.ToSingle(BitConverter.GetBytes(k.Value.Hash), 0), k.SampleOffset)); }
  static object Get(object o, string n) { return o.GetType().GetProperty(n).GetValue(o, null); }
  static int Station(string st, string dir) {
    Directory.CreateDirectory(dir); var r = Rpf(@"x64\audio\sfx\" + st + ".rpf"); var ix = new List<string>();
    foreach (var e in r.AllEntries.OfType<RpfFileEntry>().Where(x => x.NameLower.EndsWith(".awc"))) {
      var name = e.NameLower.Substring(0, e.NameLower.Length - 4); var f = new AwcFile(); f.Load(r.ExtractFile(e), e); var m = f.MultiChannelSource;
      if (m != null) {
        var ch = m.StreamFormatChunk.Channels;
        if ((int)ch[0].Codec != Mp3) {   // the older edition: CodeWalker can decode those itself
          foreach (var s in f.Streams.Where(x => x != m)) { var side = s.Name.EndsWith("_right") ? "R" : ch.Length == 1 ? "M" : "L"; Add(ix, dir, name, side, name + "." + side + ".wav", s.GetWavFile(), s.SamplesPerSecond, s.SampleCount); Marks(ix, name, s); }
          continue; }
        var outs = ch.Select(_ => new MemoryStream()).ToArray();
        foreach (var b in m.StreamBlocks) { var all = b.Channels.SelectMany(c => c.Data).ToArray(); int at = 0;         // each part is exactly as long as its header says, the next follows at a multiple of 16
          for (int i = 0; i < b.Channels.Length; i++) { int len = Convert.ToInt32(Get(b.Channels[i], "Unused3")); if (at > all.Length) at = all.Length; if (len <= 0 || at + len > all.Length) len = Math.Max(0, Math.Min(all.Length - at, b.Channels[i].Data.Length)); outs[i].Write(all, at, len); at += (len + 15) & ~15; } }
        for (int i = 0; i < ch.Length; i++) { var s = m.ChannelStreams != null ? m.ChannelStreams[i] : null; var side = s != null && s.Name.EndsWith("_right") ? "R" : ch.Length == 1 ? "M" : "L"; var fn = name + "." + side + ".mp3"; Add(ix, dir, name, side, fn, outs[i].ToArray(), ch[i].SamplesPerSecond, (long)ch[i].Samples); if (s != null) Marks(ix, name, s); }
      } else { int i = 0; foreach (var s in f.Streams) { if (s.DataChunk == null || s.FormatChunk == null) continue; bool mp3 = (int)s.FormatChunk.Codec == Mp3; Add(ix, dir, name + "." + i, "M", name + "." + (i++) + (mp3 ? ".mp3" : ".wav"), mp3 ? s.GetRawData() : s.GetWavFile(), s.FormatChunk.SamplesPerSecond, (long)s.FormatChunk.Samples); } } }
    File.WriteAllLines(Path.Combine(dir, "index.txt"), ix, new UTF8Encoding(false)); Console.WriteLine(ix.Count(x => x.StartsWith("sound")) + " sounds"); return 0;
  }
}
