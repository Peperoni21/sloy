using System;
using System.Drawing;
using System.IO;
using System.IO.Compression;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Microsoft.Web.WebView2.Core;

internal static class Helper
{
    static readonly string Root = Path.Combine(
        Environment.GetEnvironmentVariable("SLOY_HOME") ??
        Environment.GetEnvironmentVariable("SMOOTH_HOME") ??
        Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "SLOY"), "DeepL");

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    static extern IntPtr LoadLibrary(string path);

    internal static byte[] Resource(string name)
    {
        using (var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream(name))
        using (var data = new MemoryStream())
        {
            stream.CopyTo(data);
            return data.ToArray();
        }
    }

    [STAThread]
    static void Main()
    {
        AppDomain.CurrentDomain.AssemblyResolve += (sender, e) =>
            new AssemblyName(e.Name).Name == "Microsoft.Web.WebView2.Core"
                ? Assembly.Load(Resource("Microsoft.Web.WebView2.Core.dll")) : null;
        Directory.CreateDirectory(Root);
        var path = Path.Combine(Root, "WebView2Loader.dll");
        var dll = Resource("WebView2Loader.dll");
        if (!File.Exists(path) || !System.Linq.Enumerable.SequenceEqual(File.ReadAllBytes(path), dll))
            File.WriteAllBytes(path, dll);
        if (LoadLibrary(path) == IntPtr.Zero) return;
        Run();
    }

    static void Run()
    {
        using (var host = new Control())
        {
            var handle = host.Handle;
            var browser = new Browser(handle, Path.Combine(Root, "WebView"));
            // Only the STA thread touches WebView2. Each request gets an immediate
            // reply, even while the site is loading or translating in the background.
            var reader = new Thread(() =>
            {
                var json = new JavaScriptSerializer();
                using (var input = new StreamReader(Console.OpenStandardInput(), new UTF8Encoding(false)))
                using (var output = new StreamWriter(Console.OpenStandardOutput(), new UTF8Encoding(false)) { AutoFlush = true })
                {
                    string line;
                    while ((line = input.ReadLine()) != null)
                    {
                        var command = json.Deserialize<Request>(line);
                        var reply = host.Invoke(new Func<object>(() => browser.Handle(command)));
                        output.WriteLine(json.Serialize(reply));
                    }
                }
                host.BeginInvoke(new Action(Application.ExitThread));
            });
            reader.IsBackground = true;
            reader.Start();
            Application.Run();
            browser.Close();
        }
    }
}

internal class Request
{
    public string op { get; set; }
    public string id { get; set; }
    public string source { get; set; }
    public string target { get; set; }
    public string text { get; set; }

    // The local panel sends deflated UTF-8 as lowercase action names.
    public void Decode()
    {
        const string alphabet = "abcdefghijklmnopqrstuvwxyz234567";
        var compressed = new MemoryStream();
        int bits = 0, count = 0;
        foreach (var ch in text)
        {
            int value = alphabet.IndexOf(ch);
            if (value < 0) throw new InvalidDataException();
            bits = bits << 5 | value;
            count += 5;
            if (count >= 8)
            {
                count -= 8;
                compressed.WriteByte((byte)(bits >> count));
            }
        }
        compressed.Position = 0;
        using (var stream = new DeflateStream(compressed, CompressionMode.Decompress))
        using (var reader = new StreamReader(stream, new UTF8Encoding(false, true), false))
        {
            var buffer = new char[1401];
            int length = reader.ReadBlock(buffer, 0, buffer.Length);
            if (length == 0 || length > 1400) throw new InvalidDataException();
            text = new string(buffer, 0, length);
        }
    }
}

internal class Browser
{
    const string Url = "https://www.deepl.com/en/translator";
    readonly IntPtr host;
    readonly string profile;
    readonly JavaScriptSerializer json = new JavaScriptSerializer();
    CoreWebView2Controller controller;
    Task<CoreWebView2> loading;
    Request current;
    int generation;
    bool failed;
    readonly string script = Encoding.UTF8.GetString(Helper.Resource("page.js"));
    object result;

    public Browser(IntPtr host, string profile)
    {
        this.host = host;
        this.profile = profile;
    }

    public void Close()
    {
        current = null;
        result = null;
        generation++;
        failed = false;
        loading = null;
        if (controller != null) controller.Close();
        controller = null;
    }

    async Task<CoreWebView2> Open()
    {
        int version = generation;
        var env = await CoreWebView2Environment.CreateAsync(null, profile);
        if (version != generation) throw new OperationCanceledException();
        var view = await env.CreateCoreWebView2ControllerAsync(host);
        if (version != generation)
        {
            view.Close();
            throw new OperationCanceledException();
        }
        controller = view;
        controller.Bounds = new Rectangle(0, 0, 1280, 800);
        controller.IsVisible = true;
        var web = controller.CoreWebView2;
        web.Settings.IsWebMessageEnabled = false;
        web.Settings.AreHostObjectsAllowed = false;
        web.Settings.AreDevToolsEnabled = false;
        web.Settings.AreDefaultScriptDialogsEnabled = false;
        web.Settings.IsPasswordAutosaveEnabled = false;
        web.Settings.IsGeneralAutofillEnabled = false;
        web.NewWindowRequested += (s, e) => e.Handled = true;
        web.NavigationStarting += (s, e) => e.Cancel = !Allowed(e.Uri);
        web.NavigationCompleted += (s, e) =>
        {
            if (controller == view && !e.IsSuccess && e.WebErrorStatus != CoreWebView2WebErrorStatus.OperationCanceled)
                failed = true;
        };
        web.ProcessFailed += (s, e) => { if (controller == view) failed = true; };
        web.DownloadStarting += (s, e) => { e.Cancel = true; e.Handled = true; };
        web.PermissionRequested += (s, e) => e.State = CoreWebView2PermissionState.Deny;
        web.Navigate(Url);
        return web;
    }

    static bool Allowed(string address)
    {
        return address == Url || address.StartsWith(Url + "#", StringComparison.Ordinal)
            || address.StartsWith(Url + "?", StringComparison.Ordinal);
    }

    public object Handle(Request request)
    {
        if (request.op == "close") Close();
        if (request.op == "open" || request.op == "translate")
        {
            if (failed) Close();
            current = request;
            result = null;
            loading = loading ?? Open();
            Translate(request);
        }
        if (request.op == "poll" && current != null && current.id == request.id && result != null)
            return result;
        return new { id = request.id, pending = true };
    }

    async void Translate(Request request)
    {
        try
        {
            if (request.op == "translate") request.Decode();
            var web = await loading;
            var deadline = DateTime.UtcNow.AddSeconds(35);
            var code = "(" + script + ")(" + json.Serialize(request) + ")";
            while (current == request && !failed && DateTime.UtcNow < deadline)
            {
                if (Allowed(web.Source))
                {
                    var value = await web.ExecuteScriptAsync(code);
                    if (current != request) return;
                    if (value != "null")
                    {
                        if (Encoding.UTF8.GetByteCount(value) > 30000) throw new InvalidDataException();
                        result = new { id = request.id, data = json.DeserializeObject(value) };
                        return;
                    }
                }
                await Task.Delay(200);
            }
        }
        catch (Exception) { /* Handle failed initialization and navigation like a timeout. */ }
        if (current != request) return;
        Close();
        current = request;
        result = new { id = request.id, data = new { error = "DeepL не ответил. Проверьте подключение и повторите перевод." } };
    }
}
