// Tuinazookey の試験: 使っている人の画面のフォーカスを奪わずに動かす。
//   harness.exe <DLL のパス> <台本> <結果のファイル>
// ウィンドウは画面の外に、前面に出さずに開く。キーは SendInput ではなく ITfKeystrokeMgr::KeyDown で、このウィンドウの中だけに渡す。
// 台本の行:
//   type <英字>         キーを 1 つずつ渡す
//   key <名前>          SPACE ENTER ESC BACK TAB LEFT RIGHT UP DOWN HOME END DELETE PGUP PGDN F6〜F10 CONVERT 1〜9。shift+ ctrl+ を前に付けられる
//   expect <文>         入力欄の文全体が一致するか
//   show                入力欄の文を記録する
//   settext <文>        入力欄の文を入れ替え、カーソルを終わりに置く (\n は改行。expect も同じ)
//   caret <番目>        カーソルを動かす
//   clear               入力欄を空にする
//   wait <ms>
//   # で始まる行は飛ばす
using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Threading;

[ComImport, Guid("AA80E7F0-2021-11D2-93E0-0060B067B86E"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface ITfKeystrokeMgr
{
    void AdviseKeyEventSink(); void UnadviseKeyEventSink(); void GetForeground();
    [PreserveSig] int TestKeyDown(IntPtr wParam, IntPtr lParam, out int eaten);
    [PreserveSig] int TestKeyUp(IntPtr wParam, IntPtr lParam, out int eaten);
    [PreserveSig] int KeyDown(IntPtr wParam, IntPtr lParam, out int eaten);
    [PreserveSig] int KeyUp(IntPtr wParam, IntPtr lParam, out int eaten);
}

class Harness
{
    [DllImport("user32.dll")] static extern short VkKeyScanW(char ch);
    [DllImport("user32.dll")] static extern uint MapVirtualKeyW(uint code, uint type);
    [DllImport("user32.dll")] static extern bool GetKeyboardState(byte[] s);
    [DllImport("user32.dll")] static extern bool SetKeyboardState(byte[] s);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern IntPtr LoadLibraryExW(string path, IntPtr zero, uint flags);
    [DllImport("kernel32.dll")] static extern IntPtr GetProcAddress(IntPtr m, string name);
    [DllImport("ole32.dll")] static extern int CoCreateInstance(ref Guid clsid, IntPtr outer, uint ctx, ref Guid iid, [MarshalAs(UnmanagedType.IUnknown)] out object o);
    [DllImport("ole32.dll")] static extern int CoRegisterClassObject(ref Guid clsid, IntPtr factory, uint ctx, uint flags, out uint cookie);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)] delegate int GetClassFn(ref Guid clsid, ref Guid iid, out IntPtr factory);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)] delegate int ActivateFn();
    [UnmanagedFunctionPointer(CallingConvention.StdCall)] delegate int TestKeyFn(uint vk, IntPtr lparam);
    static TestKeyFn testKey;
    static TestKeyFn testKeyDown;
    [UnmanagedFunctionPointer(CallingConvention.StdCall)] delegate void SettingFn([MarshalAs(UnmanagedType.LPWStr)] string k, [MarshalAs(UnmanagedType.LPWStr)] string v);
    static SettingFn setting;

    static ITfKeystrokeMgr km;

    static void Send(ushort vk, bool shift, bool ctrl, bool repeat = false, bool alt = false)
    {
        var ks = new byte[256];
        GetKeyboardState(ks);
        ks[0x10] = (byte)(shift ? 0x80 : 0); ks[0xA0] = ks[0x10];
        ks[0x11] = (byte)(ctrl ? 0x80 : 0); ks[0xA2] = ks[0x11];
        ks[0x12] = (byte)(alt ? 0x80 : 0); ks[0xA4] = ks[0x12];
        ks[vk] = 0x80;
        SetKeyboardState(ks);
        uint scan = MapVirtualKeyW(vk, 0);
        var lp = new IntPtr((long)(1 | (scan << 16) | (repeat ? (1L << 30) : 0)));
        var sw = System.Diagnostics.Stopwatch.StartNew();
        testKey(vk, lp);
        keyMs.Add(sw.Elapsed.TotalMilliseconds);
        ks[vk] = 0;
        ks[0x10] = ks[0xA0] = ks[0x11] = ks[0xA2] = 0;
        ks[0x12] = ks[0xA4] = 0;
        SetKeyboardState(ks);
    }

    // 1打ごとの、打ってから戻るまでの時間
    static readonly List<double> keyMs = new List<double>();

    static readonly Dictionary<string, ushort> Names = new Dictionary<string, ushort> {
        {"SPACE",0x20},{"ENTER",0x0D},{"ESC",0x1B},{"BACK",0x08},{"TAB",0x09},{"LEFT",0x25},{"UP",0x26},{"RIGHT",0x27},{"DOWN",0x28},
        {"HOME",0x24},{"END",0x23},{"DELETE",0x2E},{"PGUP",0x21},{"PGDN",0x22},{"F6",0x75},{"F7",0x76},{"F8",0x77},{"F9",0x78},{"F10",0x79},
        {"CONVERT",0x1C},{"NONCONVERT",0x1D},{"CTRL",0x11},{"CAPS",0x14},
        {"OEM_1",0xBA},{"OEM_PLUS",0xBB},{"OEM_COMMA",0xBC},{"OEM_MINUS",0xBD},{"OEM_PERIOD",0xBE},{"OEM_2",0xBF},
        {"OEM_3",0xC0},{"OEM_4",0xDB},{"OEM_5",0xDC},{"OEM_6",0xDD},{"OEM_7",0xDE},{"OEM_102",0xE2},
    };

    // 名前・英大文字 1 字・数字 1 字・0x で始まる 16 進
    static ushort Vk(string k)
    {
        if (k.Length == 1 && ((k[0] >= 'A' && k[0] <= 'Z') || (k[0] >= '0' && k[0] <= '9'))) return (ushort)k[0];
        if (k.StartsWith("0x")) return Convert.ToUInt16(k.Substring(2), 16);
        return Names[k];
    }

    [STAThread]
    static int Main(string[] args)
    {
        string dll = args[0];
        var steps = new Queue<string>(File.ReadAllLines(args[1], Encoding.UTF8));
        string outPath = args[2];
        var log = new StringBuilder();
        int fails = 0, passes = 0;
        Action<string> say = s => log.AppendLine(s);

        var app = new Application();
        var box = new TextBox { FontSize = 22, AcceptsReturn = true, FontFamily = new FontFamily("Yu Gothic UI") };
        var win = new Window
        {
            Title = "Tuinazookey 試験", Width = 760, Height = 200, Content = box,
            Left = -3000, Top = -3000, ShowActivated = false, ShowInTaskbar = false, Topmost = false,
            WindowStartupLocation = WindowStartupLocation.Manual,
        };
        var timer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(100) };
        var deadline = new DispatcherTimer { Interval = TimeSpan.FromSeconds(120) };
        deadline.Tick += (s, e) => { say("FAIL timeout"); File.WriteAllText(outPath, log.ToString(), Encoding.UTF8); app.Shutdown(3); };

        win.Loaded += (s, e) =>
        {
            box.Focus();
            // COMと同じ読み方 (LOAD_WITH_ALTERED_SEARCH_PATH)。ARMのつなぐだけのDLLは、こう読まないと隣のDLLを見つけられない
            IntPtr m = LoadLibraryExW(dll, IntPtr.Zero, 8);
            if (m == IntPtr.Zero) { say("FAIL load dll"); File.WriteAllText(outPath, log.ToString()); app.Shutdown(2); return; }
            // 登録されているDLL (普段使いの版) ではなく、引数のDLLをこのプロセスの中だけで使う。PCの登録は変えない
            var tip = new Guid("B3B0E2B4-6C2A-4B2E-9C6E-2B0F2E4D7A11");
            var iidFactory = new Guid("00000001-0000-0000-C000-000000000046");
            IntPtr factory; uint cookie;
            var getClass = (GetClassFn)Marshal.GetDelegateForFunctionPointer(GetProcAddress(m, "DllGetClassObject"), typeof(GetClassFn));
            int gc = getClass(ref tip, ref iidFactory, out factory);
            if (gc != 0 || CoRegisterClassObject(ref tip, factory, 1, 1, out cookie) != 0) { say("FAIL 引数のDLLを使わせられない"); File.WriteAllText(outPath, log.ToString()); app.Shutdown(2); return; }
            var f = (ActivateFn)Marshal.GetDelegateForFunctionPointer(GetProcAddress(m, "TzkActivateOnCurrentThread"), typeof(ActivateFn));
            say("activate hr=" + f());
            testKey = (TestKeyFn)Marshal.GetDelegateForFunctionPointer(GetProcAddress(m, "TzkTestKey"), typeof(TestKeyFn));
            testKeyDown = (TestKeyFn)Marshal.GetDelegateForFunctionPointer(GetProcAddress(m, "TzkTestKeyDownOnly"), typeof(TestKeyFn));
            setting = (SettingFn)Marshal.GetDelegateForFunctionPointer(GetProcAddress(m, "TzkTestSetting"), typeof(SettingFn));
            var clsid = new Guid("529A9E6B-6587-4F23-AB9E-9C7D683E3C50");
            var iid = new Guid("AA80E7F0-2021-11D2-93E0-0060B067B86E");
            object o;
            int hr = CoCreateInstance(ref clsid, IntPtr.Zero, 1, ref iid, out o);
            km = (ITfKeystrokeMgr)o;
            say("threadmgr hr=" + hr + " focused=" + box.IsKeyboardFocused);
            timer.Start();
            deadline.Start();
        };
        timer.Tick += (s, e) =>
        {
            timer.Interval = TimeSpan.FromMilliseconds(60);
            if (steps.Count == 0)
            {
                timer.Stop();
                if (keyMs.Count > 0)
                {
                    keyMs.Sort();
                    double sum = 0;
                    foreach (var x in keyMs) sum += x;
                    say(string.Format("TIMING {0}打 平均{1:0}ms 中央{2:0}ms 最大{3:0}ms", keyMs.Count, sum / keyMs.Count, keyMs[keyMs.Count / 2], keyMs[keyMs.Count - 1]));
                }
                say(string.Format("RESULT pass={0} fail={1}", passes, fails));
                File.WriteAllText(outPath, log.ToString(), Encoding.UTF8);
                app.Shutdown(fails == 0 ? 0 : 1);
                return;
            }
            string line = steps.Dequeue();
            if (line.Length == 0 || line.StartsWith("#")) { timer.Interval = TimeSpan.FromMilliseconds(1); return; }
            int sp = line.IndexOf(' ');
            string cmd = sp < 0 ? line : line.Substring(0, sp);
            string arg = sp < 0 ? "" : line.Substring(sp + 1);
            try
            {
                switch (cmd)
                {
                    case "type":
                        foreach (char c in arg)
                        {
                            short v = VkKeyScanW(c);
                            Send((ushort)(v & 0xff), (v & 0x100) != 0, false);
                        }
                        break;
                    case "keydownonly":
                        {
                            ushort vk = Vk(arg);
                            var ks = new byte[256];
                            GetKeyboardState(ks);
                            ks[vk] = 0x80;
                            SetKeyboardState(ks);
                            uint scan = MapVirtualKeyW(vk, 0);
                            testKeyDown(vk, new IntPtr((long)(1 | (scan << 16))));
                            ks[vk] = 0;
                            SetKeyboardState(ks);
                        }
                        break;
                    case "key":
                    case "keyrepeat":
                        {
                            bool shift = false, ctrl = false, alt = false;
                            string k = arg;
                            while (true)
                            {
                                if (k.StartsWith("shift+")) { shift = true; k = k.Substring(6); }
                                else if (k.StartsWith("ctrl+")) { ctrl = true; k = k.Substring(5); }
                                else if (k.StartsWith("alt+")) { alt = true; k = k.Substring(4); }
                                else break;
                            }
                            ushort vk = Vk(k);
                            Send(vk, shift, ctrl, cmd == "keyrepeat", alt);
                        }
                        break;
                    // 押したままにする・離す (Ctrlの長押し)
                    case "hold":
                    case "release":
                        {
                            ushort vk = Vk(arg);
                            var ks = new byte[256];
                            GetKeyboardState(ks);
                            ks[vk] = (byte)(cmd == "hold" ? 0x80 : 0);
                            SetKeyboardState(ks);
                            if (cmd == "hold") testKey(vk, new IntPtr((long)(1 | (MapVirtualKeyW(vk, 0) << 16))));
                        }
                        break;
                    case "expect":
                        arg = arg.Replace("\\n", "\n");
                        if (box.Text.Replace("\r\n", "\n") == arg) { passes++; say("PASS [" + arg + "]"); }
                        else { fails++; say("FAIL expected [" + arg + "] got [" + box.Text + "]"); }
                        break;
                    case "show": say("TEXT [" + box.Text + "]"); break;
                    case "clear": box.Text = ""; break;
                    case "settext": arg = arg.Replace("\\n", "\r\n"); box.Text = arg; box.CaretIndex = arg.Length; break;
                    case "caret": box.CaretIndex = int.Parse(arg); break;
                    case "selectall": box.SelectAll(); break;
                    // 文の中をクリックした時と同じに、入力欄の側から未確定の文を終わらせる
                    case "complete":
                    {
                        var any = System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Public;
                        object ed = typeof(System.Windows.Controls.Primitives.TextBoxBase).GetProperty("TextEditor", any).GetValue(box, null);
                        object ts = ed.GetType().GetProperty("TextStore", any).GetValue(ed, null);
                        ts.GetType().GetMethod("CompleteComposition", any).Invoke(ts, null);
                        break;
                    }
                    // 書けない欄にする・戻す
                    case "readonly": box.IsReadOnly = arg == "on"; break;
                    // 入力欄が書き込みを待たせたまま返さない状態にする・戻す (ブラウザーで起きた形)
                    case "refuse":
                    {
                        var any = System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Public;
                        object ed = typeof(System.Windows.Controls.Primitives.TextBoxBase).GetProperty("TextEditor", any).GetValue(box, null);
                        object ts = ed.GetType().GetProperty("TextStore", any).GetValue(ed, null);
                        var pending = ts.GetType().GetField("_pendingAsyncLockFlags", any);
                        pending.SetValue(ts, Enum.ToObject(pending.FieldType, arg == "on" ? 6 : 0));
                        ts.GetType().GetField("_textChangeReentrencyCount", any).SetValue(ts, arg == "on" ? 1 : 0);
                        break;
                    }
                    case "set": { int q = arg.IndexOf(' '); setting(arg.Substring(0, q), arg.Substring(q + 1)); } break;
                    case "wait": timer.Interval = TimeSpan.FromMilliseconds(int.Parse(arg)); break;
                }
            }
            catch (Exception ex) { fails++; say("FAIL " + line + ": " + ex.Message); }
        };
        app.Run(win);
        return fails == 0 ? 0 : 1;
    }
}
