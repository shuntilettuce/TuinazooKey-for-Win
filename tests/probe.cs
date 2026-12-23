// 入れたDLLが、このプログラムと同じ種類 (ARM64・x64・x86) のアプリから読めるかを確かめる。
//   probe.exe com          登録 (CLSID) からCOMで作る
//   probe.exe strict       DLLの読み込み先をSystem32だけに絞ってから、comと同じことをする (ブラウザなどがする守り方)
//   probe.exe load <DLL>   場所を指定して読み、版を聞く
//   probe.exe tsf          画面の外のウィンドウで入力方式を選び、Windowsに登録から読み込ませる
//   probe.exe window       tsfと同じウィンドウを、入力方式を選ばずに開いて閉じる (tsfが落ちた時に見比べる)
// 読み込まれたtuinazookeyのDLLを全部出す。終了コード: 0 = 読めた
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Threading;

[ComImport, Guid("71C6E74C-0F28-11D8-A82A-00065B84435C"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface ITfInputProcessorProfileMgr
{
    [PreserveSig] int ActivateProfile(uint type, ushort langid, ref Guid clsid, ref Guid profile, IntPtr hkl, uint flags);
}

static class Probe
{
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern IntPtr LoadLibraryExW(string path, IntPtr zero, uint flags);
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool SetDefaultDllDirectories(uint flags);
    [DllImport("kernel32.dll", SetLastError = true)] static extern IntPtr GetProcAddress(IntPtr m, string name);
    [DllImport("kernel32.dll")] static extern void GetNativeSystemInfo(byte[] info);
    [DllImport("kernel32.dll")] static extern void GetSystemInfo(byte[] info);
    [DllImport("ole32.dll")] static extern int CoCreateInstance(ref Guid clsid, IntPtr outer, uint ctx, ref Guid iid, out IntPtr o);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)] delegate int VersionFn([Out] ushort[] buf, int cap);

    static Guid tip = new Guid("B3B0E2B4-6C2A-4B2E-9C6E-2B0F2E4D7A11");
    static Guid profile = new Guid("9E3A2F11-7C4B-4D2A-8E61-5D0B3C7A9F22");

    static string Arch(byte[] b)
    {
        int a = BitConverter.ToUInt16(b, 0);
        return a == 12 ? "ARM64" : a == 9 ? "x64" : a == 0 ? "x86" : a.ToString();
    }

    static int Modules()
    {
        int n = 0;
        foreach (ProcessModule m in Process.GetCurrentProcess().Modules)
            if (m.ModuleName.StartsWith("tuinazookey", StringComparison.OrdinalIgnoreCase)) { Console.WriteLine("  loaded " + m.FileName); n++; }
        return n;
    }

    [STAThread]
    static int Main(string[] args)
    {
        Console.OutputEncoding = Encoding.UTF8;
        byte[] me = new byte[64], pc = new byte[64];
        GetSystemInfo(me); GetNativeSystemInfo(pc);
        Console.WriteLine("{0}: process={1} system={2}", args[0], Arch(me), Arch(pc));
        if (args[0] == "com" || args[0] == "strict")
        {
            if (args[0] == "strict") Console.WriteLine("  SetDefaultDllDirectories " + SetDefaultDllDirectories(0x800));
            var unk = new Guid("00000000-0000-0000-C000-000000000046");
            IntPtr o;
            int hr = CoCreateInstance(ref tip, IntPtr.Zero, 1, ref unk, out o);
            Console.WriteLine("  CoCreateInstance hr=0x{0:X8}", hr);
            return hr == 0 && Modules() > 0 ? 0 : 1;
        }
        if (args[0] == "load")
        {
            IntPtr m = LoadLibraryExW(args[1], IntPtr.Zero, 8); // COMと同じ読み方
            Console.WriteLine("  LoadLibrary {0} err={1}", m != IntPtr.Zero, Marshal.GetLastWin32Error());
            if (m == IntPtr.Zero) return 1;
            IntPtr p = GetProcAddress(m, "TzkVersionString");
            Console.WriteLine("  GetProcAddress {0} err={1}", p != IntPtr.Zero, Marshal.GetLastWin32Error());
            if (p == IntPtr.Zero) return 1;
            var buf = new ushort[64];
            int n = ((VersionFn)Marshal.GetDelegateForFunctionPointer(p, typeof(VersionFn)))(buf, buf.Length);
            Console.WriteLine("  version " + new string(Array.ConvertAll(buf, c => (char)c), 0, Math.Max(0, n)));
            Modules();
            return n > 0 ? 0 : 1;
        }
        // tsf: このプロセスの中だけで入力方式を選ぶ。画面の外に、前面に出さずに開く
        int res = 1;
        var app = new Application();
        var box = new TextBox();
        var win = new Window { Width = 300, Height = 100, Content = box, Left = -3000, Top = -3000, ShowActivated = false, ShowInTaskbar = false, WindowStartupLocation = WindowStartupLocation.Manual };
        var t = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(1500) };
        win.Loaded += (s, e) =>
        {
            box.Focus();
            if (args[0] == "window") { t.Start(); return; }
            var mgr = (ITfInputProcessorProfileMgr)Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid("33C53A50-F456-4884-B049-85FD643ECFED")));
            int hr = mgr.ActivateProfile(1, 0x0411, ref tip, ref profile, IntPtr.Zero, 0x10000000 | 0x4);
            Console.WriteLine("  ActivateProfile hr=0x{0:X8}", hr);
            t.Start();
        };
        t.Tick += (s, e) => { t.Stop(); res = Modules() > 0 || args[0] == "window" ? 0 : 1; app.Shutdown(res); };
        app.Run(win);
        // ここまで来て終了コードが0でない時は、終わる時に落ちている
        Console.WriteLine("  閉じた res={0}", res);
        return res;
    }
}
