using System;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows.Automation;

public static class NshUi
{
    const int TimeoutMs = 10000;
    public const string Win32Class = "ScauLink.Native.Window";
    public const string NshClass = "NshWindow";


    delegate bool WindowVisitor(IntPtr window, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumWindows(WindowVisitor visitor, IntPtr data);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr window, StringBuilder name, int capacity);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr window, uint message, IntPtr wp, IntPtr lp);
    static Process Launch(string executable, string scenario)
    {
        var info = new ProcessStartInfo(executable, scenario) {
            UseShellExecute = false, WorkingDirectory = Path.GetDirectoryName(executable)
        };

        return Process.Start(info);
    }

    static void StillRunning(Process process, Stopwatch timer, string step)
    {
        if (process.HasExited)
            throw new InvalidOperationException(step + ": demo exited with code " + process.ExitCode);
        if (timer.ElapsedMilliseconds > TimeoutMs)
            throw new TimeoutException(step + ": did not finish in " + TimeoutMs + " ms");
    }

    static IntPtr FindWindow(int pid, string windowClass)
    {
        var result = IntPtr.Zero;
        var classBuffer = new StringBuilder(96);
        EnumWindows((window, data) => {
            uint owner;
            GetWindowThreadProcessId(window, out owner);
            if (owner != (uint)pid || !IsWindowVisible(window))
                return true;
            GetClassName(window, classBuffer, classBuffer.Capacity);
            if (classBuffer.ToString() != windowClass)
                return true;
            result = window;
            return false;
        }, IntPtr.Zero);
        return result;
    }

    static IntPtr WaitWindow(Process process, string windowClass, Stopwatch timer)
    {
        for (;;)
        {
            StillRunning(process, timer, "waiting for the top-level " + windowClass + " window");
            var window = FindWindow(process.Id, windowClass);
            if (window != IntPtr.Zero)
                return window;
            Thread.Sleep(2);
        }
    }

    static AutomationElement WaitElement(Process process, IntPtr window, Stopwatch timer,
                                         string description, Func<AutomationElement, AutomationElement> find)
    {
        for (;;)
        {
            StillRunning(process, timer, description);
            try
            {
                var element = find(AutomationElement.FromHandle(window));
                if (element != null)
                    return element;
            }
            catch (ElementNotAvailableException) { }
            Thread.Sleep(2);
        }
    }

    static AutomationElement WaitButton(Process process, IntPtr window, string caption, Stopwatch timer)
    {
        var condition = new AndCondition(
            new PropertyCondition(AutomationElement.ControlTypeProperty, ControlType.Button),
            new PropertyCondition(AutomationElement.NameProperty, caption),
            new PropertyCondition(AutomationElement.IsOffscreenProperty, false),
            new PropertyCondition(AutomationElement.IsEnabledProperty, true));
        return WaitElement(process, window, timer, "waiting for button " + caption,
            root => root.FindFirst(TreeScope.Descendants, condition));
    }

    static void Invoke(AutomationElement element)
    {
        object pattern;
        if (!element.TryGetCurrentPattern(InvokePattern.Pattern, out pattern))
            throw new InvalidOperationException("Button does not support UI Automation Invoke: " + element.Current.Name);
        ((InvokePattern)pattern).Invoke();
    }

    [StructLayout(LayoutKind.Sequential)]
    struct Point { public int X, Y; }
    [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr window, ref Point pt);
    [DllImport("user32.dll")] static extern bool ScreenToClient(IntPtr window, ref Point pt);
    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr value);

    [StructLayout(LayoutKind.Sequential)]
    struct ClientRect { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr window, out ClientRect rect);
    [DllImport("user32.dll")] static extern uint GetDpiForWindow(IntPtr window);
    [DllImport("user32.dll")] static extern IntPtr SendMessage(IntPtr window, uint message, IntPtr wp, IntPtr lp);

    [DllImport("user32.dll")] static extern bool IsWindow(IntPtr window);
    static void CheckHeader(IntPtr window) {
        ClientRect rect;
        if(!GetClientRect(window,out rect))throw new Exception("Cannot measure title bar");
        var scale=GetDpiForWindow(window)/96.0;
        // WM_NCHITTEST should see caption, minimize, maximize and close.
        int[] x={rect.Right/2,rect.Right-(int)(115*scale),rect.Right-(int)(69*scale),rect.Right-(int)(23*scale)};
        int[] expected={2,8,9,20};
        for(int i=0;i<x.Length;i++){
            var pt=new Point { X=x[i], Y=(int)(22*scale) };
            if(!ClientToScreen(window,ref pt) ||
                SendMessage(window,0x84,IntPtr.Zero,new IntPtr((pt.Y<<16)|(pt.X&65535))).ToInt32()!=expected[i])
                throw new Exception("Unexpected title bar hit target at "+x[i]);
        }
    }

    static Point AccountPoint(Process process, IntPtr window, string account) {
        var entry = WaitElement(process, window, Stopwatch.StartNew(), account,
            root => root.FindFirst(TreeScope.Descendants, new PropertyCondition(AutomationElement.NameProperty, account)));
        var r = entry.Current.BoundingRectangle;
        var pt = new Point { X = (int)r.Left + 8, Y = (int)(r.Top + r.Height/2) };
        if (!ScreenToClient(window, ref pt)) throw new Exception("Could not locate account");
        return pt;
    }

    static void Mouse(IntPtr window, uint msg, int buttons, Point pt) {
        if(!PostMessage(window,msg,new IntPtr(buttons),new IntPtr((pt.Y<<16)|(pt.X&65535))))
            throw new Exception("Could not send demo mouse input");
    }

    static void DoubleLeft(Process p, IntPtr window, string account) {
        Thread.Sleep(550);
        var pt = AccountPoint(p,window,account);
        Mouse(window,0x200,0,pt);
        for(int n=0;n<2;n++) {
            Mouse(window,n==0?0x201u:0x203u,1,pt);
            Mouse(window,0x202,0,pt);
            Thread.Sleep(75);
        }
        Thread.Sleep(350);
        if(FindWindow(p.Id,"NshPopup")!=IntPtr.Zero) throw new Exception("Double left-click opened menu");
        ExpectText(p,window,"管理账号");
    }

    static AutomationElementCollection BindingFields(Process p, IntPtr window, bool portal) {
        Invoke(WaitButton(p,window,portal?"绑定统一门户账号":"绑定校园网账号",Stopwatch.StartNew()));
        WaitButton(p,window,"保存",Stopwatch.StartNew());
        var fields=AutomationElement.FromHandle(window).FindAll(TreeScope.Descendants,
            new PropertyCondition(AutomationElement.ControlTypeProperty,ControlType.Edit));
        if(fields.Count!=2 || !fields[1].Current.IsPassword)throw new Exception("Expected login and masked password");
        return fields;
    }

    static void WaitBindingClosed(Process p, IntPtr window) {
        var fields=new PropertyCondition(AutomationElement.ControlTypeProperty,ControlType.Edit);
        // The native dialog can disappear between two UI Automation reads.
        WaitElement(p,window,Stopwatch.StartNew(),"closing binding dialog",root=>
            root.FindFirst(TreeScope.Descendants,fields)==null ? root : null);
        ExpectText(p,window,"管理账号");
    }

    static void BindAccount(Process p, IntPtr window, bool portal) {
        var fields=BindingFields(p,window,portal);
        ((ValuePattern)fields[0].GetCurrentPattern(ValuePattern.Pattern)).SetValue(portal?"portal-test-user":"20260099");
        var password=(ValuePattern)fields[1].GetCurrentPattern(ValuePattern.Pattern);
        password.SetValue("demo-only");
        if(portal){
            Invoke(WaitButton(p,window,"测试门户密码",Stopwatch.StartNew()));
            Invoke(WaitButton(p,window,"失败",Stopwatch.StartNew()));
            WaitButton(p,window,"失败",Stopwatch.StartNew());
            password.SetValue("demo-portal");
            Invoke(WaitButton(p,window,"测试门户密码",Stopwatch.StartNew()));
            Invoke(WaitButton(p,window,"测试成功",Stopwatch.StartNew()));
            WaitButton(p,window,"测试成功",Stopwatch.StartNew());
        }
        Invoke(WaitButton(p,window,"保存",Stopwatch.StartNew()));
        WaitBindingClosed(p,window);
    }

    static void VerifySavedLogin(Process p, IntPtr window, bool portal) {
        var fields=BindingFields(p,window,portal);
        if(((ValuePattern)fields[0].GetCurrentPattern(ValuePattern.Pattern)).Current.Value!=(portal?"portal-test-user":"20260099"))
            throw new Exception("Saved login changed");
        Invoke(WaitButton(p,window,"显示密码",Stopwatch.StartNew()));
        WaitButton(p,window,"隐藏密码",Stopwatch.StartNew());
        if(fields[1].Current.IsPassword || ((ValuePattern)fields[1].GetCurrentPattern(ValuePattern.Pattern)).Current.Value!=(portal?"demo-portal":"demo-only"))
            throw new Exception("Saved password did not reveal correctly");
        Invoke(WaitButton(p,window,"隐藏密码",Stopwatch.StartNew()));
        WaitButton(p,window,"显示密码",Stopwatch.StartNew());
        if(!fields[1].Current.IsPassword)throw new Exception("Password did not mask again");
    }

    static void AccountAction(Process process, IntPtr window, string caption, string account="20260099", bool firstRow=true) {
        Thread.Sleep(450);
        var point=AccountPoint(process,window,account);
        if(caption=="删除") point.X+=90;
        Mouse(window,0x200,0,point);
        Mouse(window,0x204,2,point);
        Mouse(window,0x205,0,point);
        var popup=WaitWindow(process,"NshPopup",Stopwatch.StartNew());
        // The popup HWND includes transparent shadow padding. Measure its first item.
        if(!ClientToScreen(window,ref point))throw new Exception("Could not locate pointer");
        WaitElement(process,popup,Stopwatch.StartNew(),"menu at pointer",root=> {
            var first=root.FindFirst(TreeScope.Descendants,new PropertyCondition(
                AutomationElement.ControlTypeProperty,ControlType.MenuItem));
            if(first==null)return null;
            var bounds=first.Current.BoundingRectangle;
            return Math.Abs(bounds.Left-point.X)<=20 && Math.Abs(bounds.Top-point.Y)<=20 ? first : null;
        });
        var menu=AutomationElement.FromHandle(popup);
        var entries=menu.FindAll(TreeScope.Descendants,
            new PropertyCondition(AutomationElement.ControlTypeProperty,ControlType.MenuItem));
        var expected=firstRow ? new[]{"管理","校园网","删除"} : new[]{"置顶","管理","校园网","删除"};
        if(entries.Count!=expected.Length)throw new Exception("Unexpected account menu item count");
        for(int i=0;i<expected.Length;i++)
            if(entries[i].Current.Name!=expected[i])throw new Exception("Unexpected account menu order");
        Invoke(WaitElement(process,popup,Stopwatch.StartNew(),caption,root=>
            root.FindFirst(TreeScope.Descendants,new AndCondition(
                new PropertyCondition(AutomationElement.ControlTypeProperty,ControlType.MenuItem),
                new PropertyCondition(AutomationElement.NameProperty,caption)))));
    }

    static void WaitAccountRow(Process process, IntPtr window, string id, int y) {
        var timer=Stopwatch.StartNew();
        while(Math.Abs(AccountPoint(process,window,id).Y-y)>3) {
            StillRunning(process,timer,"waiting for account "+id+" to move to "+y);
            Thread.Sleep(30);
        }
    }

    static void CheckDrag(Process process, IntPtr window) {
        var from=AccountPoint(process,window,"20260088");
        var middle=AccountPoint(process,window,"20260089");
        var last=AccountPoint(process,window,"20260090");
        Mouse(window,0x200,0,from);
        Mouse(window,0x201,1,from);
        for(int i=1;i<=12;i++){
            Thread.Sleep(15);
            Mouse(window,0x200,1,new Point {X=from.X-i*3,Y=from.Y+(last.Y-from.Y)*i/12});
        }
        // Both neighbours must make room while the mouse is still down.
        WaitAccountRow(process,window,"20260089",from.Y);
        WaitAccountRow(process,window,"20260090",middle.Y);
        var drop=new Point {X=from.X-36,Y=middle.Y+12};
        Mouse(window,0x200,1,drop);
        WaitAccountRow(process,window,"20260090",last.Y);
        Mouse(window,0x202,0,drop);
        WaitAccountRow(process,window,"20260088",middle.Y);
        Thread.Sleep(600);
        var settled=AccountPoint(process,window,"20260088");
        if(Math.Abs(settled.X-from.X)>3 || Math.Abs(settled.Y-middle.Y)>3 ||
            Math.Abs(AccountPoint(process,window,"20260089").Y-from.Y)>3)
            throw new Exception("Account did not settle into the new slot");
    }

    static void ExpectText(Process process, IntPtr window, string text)
    {
        var condition = new AndCondition(
            new PropertyCondition(AutomationElement.ControlTypeProperty, ControlType.Text),
            new PropertyCondition(AutomationElement.IsOffscreenProperty, false));
        WaitElement(process, window, Stopwatch.StartNew(), "waiting for text " + text, root => {
            foreach (AutomationElement element in root.FindAll(TreeScope.Descendants, condition))
                if (element.Current.Name.Contains(text))
                    return element;
            return null;
        });
    }

    static void CloseDemo(Process process, IntPtr window, string windowClass)
    {
        if (process.HasExited)
            return;
        // Win32 closes to the tray. Deliver its existing shutdown message to
        // this one demo window only. The NSH window handles normal close.
        uint message = windowClass == Win32Class ? 0x0016u : 0x0010u;
        if (window != IntPtr.Zero && PostMessage(window, message, new IntPtr(1), IntPtr.Zero)
            && process.WaitForExit(4000))
        {
            if (process.ExitCode != 0)
                throw new InvalidOperationException("Demo did not close cleanly: " + process.ExitCode);
            return;
        }
        process.Kill();
        process.WaitForExit();
        if (window != IntPtr.Zero)
            throw new TimeoutException("Demo did not shut down");
    }

    public static void SmokeNsh(string candidate)
    {
        SetThreadDpiAwarenessContext(new IntPtr(-4));
        foreach(var mode in new[]{"--demo-package --demo-network-only","--demo-package --demo-1x"})
        using(var process=Launch(candidate,mode)){
            var window=IntPtr.Zero;
            try{
                window=WaitWindow(process,NshClass,Stopwatch.StartNew());
                ExpectText(process,window,"136.50");
                if(mode.Contains("network-only"))ExpectText(process,window,"账号未确认");
                else {
                    Invoke(WaitButton(process,window,"账号",Stopwatch.StartNew()));
                    ExpectText(process,window,"活跃中");
                    Thread.Sleep(450);
                    AccountAction(process,window,"校园网","20260088");
                    ExpectText(process,window,"运行中");
                    Invoke(WaitButton(process,window,"暂停校园网",Stopwatch.StartNew()));
                    ExpectText(process,window,"已停止");
                    Invoke(WaitButton(process,window,"恢复校园网",Stopwatch.StartNew()));
                    ExpectText(process,window,"运行中");
                    Invoke(WaitButton(process,window,"关闭",Stopwatch.StartNew()));
                    Thread.Sleep(350);
                    var first=AccountPoint(process,window,"20260088").Y;
                    var second=AccountPoint(process,window,"20260089").Y;
                    var third=AccountPoint(process,window,"20260090").Y;
                    AccountAction(process,window,"置顶","20260090",false);
                    WaitAccountRow(process,window,"20260090",first);
                    WaitAccountRow(process,window,"20260088",second);
                    WaitAccountRow(process,window,"20260089",third);
                    AccountAction(process,window,"删除","20260088",false);
                    ExpectText(process,window,"删除账号？");
                    ExpectText(process,window,"当前连接会保留");
                    Invoke(WaitButton(process,window,"取消",Stopwatch.StartNew()));
                    Thread.Sleep(350);
                    WaitAccountRow(process,window,"20260088",second);
                    WaitAccountRow(process,window,"20260089",third);
                    AccountAction(process,window,"删除","20260088",false);
                    Invoke(WaitButton(process,window,"确认删除",Stopwatch.StartNew()));
                    ExpectText(process,window,"已连接");
                    WaitAccountRow(process,window,"20260089",second);
                    WaitAccountRow(process,window,"20260090",first);
                    Thread.Sleep(300);
                    if(AutomationElement.FromHandle(window).FindFirst(TreeScope.Descendants,
                        new PropertyCondition(AutomationElement.NameProperty,"20260088"))!=null)
                        throw new Exception("Online demo account was not removed");
                }
            }finally{CloseDemo(process,window,NshClass);}
        }
        foreach(var mode in new[]{"--demo-first-run","--demo-first-run --mini"})
        using(var process=Launch(candidate,mode)){
            var window=IntPtr.Zero;
            try{
                window=WaitWindow(process,NshClass,Stopwatch.StartNew());
                ExpectText(process,window,"添加账号");
                CheckHeader(window);
                bool portalFirst=mode.Contains("mini");
                BindAccount(process,window,portalFirst);
                BindAccount(process,window,!portalFirst);
                Invoke(WaitButton(process,window,"返回",Stopwatch.StartNew()));
                AccountPoint(process,window,"20260099");
                ExpectText(process,window,"统一门户");
                DoubleLeft(process,window,"20260099");
                VerifySavedLogin(process,window,false);
                Invoke(WaitButton(process,window,"关闭",Stopwatch.StartNew()));
                WaitBindingClosed(process,window);
                VerifySavedLogin(process,window,true);
                Invoke(WaitButton(process,window,"解除绑定",Stopwatch.StartNew()));
                Invoke(WaitButton(process,window,"确认解除绑定",Stopwatch.StartNew()));
                WaitBindingClosed(process,window);
                Invoke(WaitButton(process,window,"返回",Stopwatch.StartNew()));
                ExpectText(process,window,"20260099");
                AccountAction(process,window,"校园网");
                ExpectText(process,window,"请在账号中填写统一门户密码");
                Invoke(WaitButton(process,window,"重新查询",Stopwatch.StartNew()));
                WaitButton(process,window,"重新查询",Stopwatch.StartNew());
                Invoke(WaitButton(process,window,"关闭",Stopwatch.StartNew()));
                AccountAction(process,window,"删除");
                Invoke(WaitButton(process,window,"确认删除",Stopwatch.StartNew()));
                ExpectText(process,window,"暂无");
                WaitButton(process,window,"新增",Stopwatch.StartNew());
            }finally{CloseDemo(process,window,NshClass);}
        }
        using(var process=Launch(candidate,"--demo-web-portal")){
            var window=IntPtr.Zero;
            try{
                window=WaitWindow(process,NshClass,Stopwatch.StartNew());
                Invoke(WaitButton(process,window,"连接校园网",Stopwatch.StartNew()));
                ExpectText(process,window,"https://portal.example.test");
                Invoke(WaitButton(process,window,"确认认证地址并继续",Stopwatch.StartNew()));
                ExpectText(process,window,"已连接");
            }finally{CloseDemo(process,window,NshClass);}
        }
        using (var process = Launch(candidate, "--demo"))
        {
            var window = IntPtr.Zero;
            try
            {
                window = WaitWindow(process, NshClass, Stopwatch.StartNew());
                if (FindWindow(process.Id, Win32Class) != IntPtr.Zero)
                    throw new InvalidOperationException("The test frontend opened the legacy Win32 shell");
                ExpectText(process, window, "未连接");
                Invoke(WaitButton(process, window, "收起详情", Stopwatch.StartNew()));
                Invoke(WaitButton(process, window, "连接详情", Stopwatch.StartNew()));
                ExpectText(process, window, "在线时长");
                foreach (var mode in new[] {"无线 802.1X", "有线 802.1X", "无线 Web"})
                {
                    var picker = WaitElement(process, window, Stopwatch.StartNew(), "mode selector",
                        root => root.FindFirst(TreeScope.Descendants, new AndCondition(
                            new PropertyCondition(AutomationElement.ControlTypeProperty, ControlType.ComboBox),
                            new PropertyCondition(AutomationElement.IsEnabledProperty, true))));
                    ((ExpandCollapsePattern)picker.GetCurrentPattern(ExpandCollapsePattern.Pattern)).Expand();
                    var popup = WaitWindow(process, "NshPopup", Stopwatch.StartNew());
                    var choice = WaitElement(process, popup, Stopwatch.StartNew(), mode,
                        root => root.FindFirst(TreeScope.Descendants, new AndCondition(
                            new PropertyCondition(AutomationElement.ControlTypeProperty, ControlType.ListItem),
                            new PropertyCondition(AutomationElement.NameProperty, mode))));
                    var list = AutomationElement.FromHandle(popup).FindFirst(TreeScope.Descendants,
                        new PropertyCondition(AutomationElement.ControlTypeProperty, ControlType.List));
                    if (list == null || list.Current.BoundingRectangle.Top <= picker.Current.BoundingRectangle.Bottom)
                        throw new Exception("The mode list needs a gap below the picker");
                    Invoke(choice);
                    ExpectText(process, window, mode);
                }
                Invoke(WaitButton(process, window, "连接校园网", Stopwatch.StartNew()));
                ExpectText(process, window, "已连接");
                WaitElement(process,window,Stopwatch.StartNew(),"disabled mode selector",root=>
                    root.FindFirst(TreeScope.Descendants,new AndCondition(
                        new PropertyCondition(AutomationElement.ControlTypeProperty,ControlType.ComboBox),
                        new PropertyCondition(AutomationElement.IsEnabledProperty,false))));
                Invoke(WaitButton(process, window, "断开连接", Stopwatch.StartNew()));
                ExpectText(process, window, "未连接");
                WaitElement(process,window,Stopwatch.StartNew(),"enabled mode selector",root=>
                    root.FindFirst(TreeScope.Descendants,new AndCondition(
                        new PropertyCondition(AutomationElement.ControlTypeProperty,ControlType.ComboBox),
                        new PropertyCondition(AutomationElement.IsEnabledProperty,true))));
                Invoke(WaitButton(process, window, "账号", Stopwatch.StartNew()));
                ExpectText(process, window, "20260088");
                Thread.Sleep(300);
                CheckDrag(process,window);
                Invoke(WaitButton(process, window, "设置", Stopwatch.StartNew()));
                foreach (var part in new[] { new[]{"重连小时","06","03"}, new[]{"重连分钟","00","04"} }) {
                    var picker = WaitElement(process,window,Stopwatch.StartNew(),part[0],root=>
                        root.FindFirst(TreeScope.Descendants,new AndCondition(
                            new PropertyCondition(AutomationElement.NameProperty,part[0]),
                            new PropertyCondition(AutomationElement.IsEnabledProperty,true))));
                    if (picker.FindFirst(TreeScope.Descendants,new PropertyCondition(AutomationElement.NameProperty,part[1])) == null)
                        throw new Exception("Unexpected default daily reconnect time");
                    ((ExpandCollapsePattern)picker.GetCurrentPattern(ExpandCollapsePattern.Pattern)).Expand();
                    var popup = WaitWindow(process,"NshPopup",Stopwatch.StartNew());
                    Invoke(WaitElement(process,popup,Stopwatch.StartNew(),part[2],root=>
                        root.FindFirst(TreeScope.Descendants,new AndCondition(
                            new PropertyCondition(AutomationElement.ControlTypeProperty,ControlType.ListItem),
                            new PropertyCondition(AutomationElement.NameProperty,part[2])))));
                    ExpectText(process,window,part[2]);
                    // NSH keeps the outgoing list alive during its closing spring.
                    var closing = Stopwatch.StartNew();
                    while (IsWindow(popup) && closing.ElapsedMilliseconds < 1500) Thread.Sleep(20);
                }
                var startup = WaitElement(process,window,Stopwatch.StartNew(),"startup selector",root=>
                    root.FindFirst(TreeScope.Descendants,new PropertyCondition(AutomationElement.ControlTypeProperty,ControlType.ComboBox)));
                Thread.Sleep(300);
                ((ExpandCollapsePattern)startup.GetCurrentPattern(ExpandCollapsePattern.Pattern)).Expand();
                var menu=WaitWindow(process,"NshPopup",Stopwatch.StartNew());
                var listBox=WaitElement(process,menu,Stopwatch.StartNew(),"startup options",root=>
                    root.FindFirst(TreeScope.Descendants,new PropertyCondition(AutomationElement.ControlTypeProperty,ControlType.List)));
                if(Math.Abs(listBox.Current.BoundingRectangle.Width-startup.Current.BoundingRectangle.Width)>2)
                    throw new Exception("Startup menu must match its trigger width");
                Invoke(WaitElement(process,menu,Stopwatch.StartNew(),"startup Web",root=>
                    root.FindFirst(TreeScope.Descendants,new PropertyCondition(AutomationElement.NameProperty,"无线 Web"))));
                ExpectText(process,window,"开机连接：无线 Web");
                ExpectText(process,window,"03");
                ExpectText(process,window,"04");
                Invoke(WaitButton(process, window, "记录", Stopwatch.StartNew()));
                ExpectText(process, window, "互联网检查通过");
                ExpectText(process, window, "96 / 96 条");
                var search=WaitElement(process,window,Stopwatch.StartNew(),"log search",root=>
                    root.FindFirst(TreeScope.Descendants,new PropertyCondition(AutomationElement.ControlTypeProperty,ControlType.Edit)));
                var query = (ValuePattern)search.GetCurrentPattern(ValuePattern.Pattern);
                query.SetValue("没有匹配项");
                ExpectText(process,window,"暂无");
                query.SetValue("登录失败");
                ExpectText(process,window,"9 / 9 条");
                ExpectText(process,window,"登录失败");
            }
            finally { CloseDemo(process, window, NshClass); }
        }
    }
}
