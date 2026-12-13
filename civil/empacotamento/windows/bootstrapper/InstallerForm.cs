using System.Diagnostics;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;

namespace TRSulSetup;

internal sealed class InstallerForm : Form
{
    private const int WmNcLButtonDown = 0x00A1;
    private const int HtCaption = 0x0002;
    private const int DwmwaWindowCornerPreference = 33;
    private const int DwmwcpRound = 2;
    private const long RequiredBytes = 192_937_984; // ~184 MB

    private readonly string _version;
    private readonly string _workDir;
    private readonly string _webviewDataDir;
    private readonly WebView2 _webView;
    private string _installedDir;
    private string? _lastLogPath;
    private bool _installing;

    [DllImport("user32.dll")]
    private static extern bool ReleaseCapture();

    [DllImport("user32.dll")]
    private static extern IntPtr SendMessage(IntPtr hWnd, int msg, IntPtr wParam, IntPtr lParam);

    [DllImport("dwmapi.dll")]
    private static extern int DwmSetWindowAttribute(
        IntPtr hwnd,
        int dwAttribute,
        ref int pvAttribute,
        int cbAttribute
    );

    protected override CreateParams CreateParams
    {
        get
        {
            var cp = base.CreateParams;
            cp.ClassStyle |= 0x00020000; // CS_DROPSHADOW
            return cp;
        }
    }

    public InstallerForm(string version)
    {
        _version = version;
        _installedDir = Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),
            "TRSul CAD"
        );
        var suffix = Guid.NewGuid().ToString("N")[..8];
        _workDir = Path.Combine(Path.GetTempPath(), $"TRSulSetup-{suffix}");
        _webviewDataDir = Path.Combine(_workDir, "wv2");

        Text = "TRSul Engenharia — Instalador TRSul CAD";
        FormBorderStyle = FormBorderStyle.None;
        StartPosition = FormStartPosition.CenterScreen;
        AutoScaleMode = AutoScaleMode.Dpi;
        ClientSize = new Size(900, 600);
        BackColor = Color.FromArgb(11, 59, 73);
        DoubleBuffered = true;

        try
        {
            Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath);
        }
        catch
        {
            // Ícone padrão se indisponível.
        }

        _webView = new WebView2
        {
            Dock = DockStyle.Fill,
            DefaultBackgroundColor = Color.FromArgb(11, 59, 73),
        };
        Controls.Add(_webView);

        Load += async (_, _) => await InitializeAsync();
        FormClosed += (_, _) => CleanupTemp();
    }

    protected override void OnHandleCreated(EventArgs e)
    {
        base.OnHandleCreated(e);
        var scale = DeviceDpi / 96.0;
        var workArea = Screen.FromHandle(Handle).WorkingArea;
        var targetW = Math.Min((int)Math.Round(900 * scale), (int)Math.Round(workArea.Width * 0.92));
        var targetH = Math.Min((int)Math.Round(600 * scale), (int)Math.Round(workArea.Height * 0.92));
        ClientSize = new Size(targetW, targetH);
        CenterToScreen();
        try
        {
            int pref = DwmwcpRound;
            DwmSetWindowAttribute(Handle, DwmwaWindowCornerPreference, ref pref, sizeof(int));
        }
        catch
        {
            // Windows 10 ignora DWMWA_WINDOW_CORNER_PREFERENCE.
        }
    }

    private async Task InitializeAsync()
    {
        try
        {
            Directory.CreateDirectory(_webviewDataDir);
            var env = await CoreWebView2Environment.CreateAsync(null, _webviewDataDir);
            await _webView.EnsureCoreWebView2Async(env);

            var settings = _webView.CoreWebView2.Settings;
            settings.AreDefaultContextMenusEnabled = false;
            settings.AreDevToolsEnabled = false;
            settings.IsZoomControlEnabled = false;
            settings.IsStatusBarEnabled = false;
            settings.AreBrowserAcceleratorKeysEnabled = false;

            _webView.CoreWebView2.WebMessageReceived += OnWebMessageReceived;

            var html = LoadEmbeddedText("TRSulSetup.installer.html");
            _webView.NavigateToString(html);
        }
        catch
        {
            // Fallback seguro caso o WebView2 Runtime não esteja instalado na máquina.
            FallbackToNativeMsi();
        }
    }

    private void FallbackToNativeMsi()
    {
        try
        {
            var msiPath = ExtractEmbeddedMsi();
            if (msiPath is null)
            {
                MessageBox.Show(
                    "Pacote MSI interno não encontrado no instalador.",
                    "TRSul Engenharia — Instalador",
                    MessageBoxButtons.OK,
                    MessageBoxIcon.Error
                );
                Close();
                return;
            }

            var proc = Process.Start(
                new ProcessStartInfo
                {
                    FileName = "msiexec.exe",
                    Arguments = $"/i \"{msiPath}\"",
                    UseShellExecute = true,
                }
            );
            proc?.WaitForExit();
        }
        catch (Exception ex)
        {
            MessageBox.Show(
                $"Não foi possível iniciar a instalação: {ex.Message}",
                "TRSul Engenharia — Instalador",
                MessageBoxButtons.OK,
                MessageBoxIcon.Error
            );
        }
        finally
        {
            Close();
        }
    }

    private void OnWebMessageReceived(object? sender, CoreWebView2WebMessageReceivedEventArgs e)
    {
        try
        {
            using var doc = JsonDocument.Parse(e.WebMessageAsJson);
            var root = doc.RootElement;
            if (!root.TryGetProperty("type", out var typeProp))
            {
                return;
            }
            var type = typeProp.GetString();

            switch (type)
            {
                case "ready":
                    PostMessage(
                        new
                        {
                            type = "init",
                            version = _version,
                            defaultDir = EnsureTrailingSeparator(_installedDir),
                            freeBytes = GetFreeDiskSpace(_installedDir),
                            requiredBytes = RequiredBytes,
                        }
                    );
                    break;

                case "drag":
                    ReleaseCapture();
                    SendMessage(Handle, WmNcLButtonDown, (IntPtr)HtCaption, IntPtr.Zero);
                    break;

                case "minimize":
                    WindowState = FormWindowState.Minimized;
                    break;

                case "close":
                    if (!_installing)
                    {
                        Close();
                    }
                    break;

                case "browse":
                    HandleBrowse(
                        root.TryGetProperty("currentDir", out var cur) ? cur.GetString() : null
                    );
                    break;

                case "checkDisk":
                    var candidate = root.TryGetProperty("path", out var p) ? p.GetString() : null;
                    PostMessage(
                        new
                        {
                            type = "diskInfo",
                            freeBytes = GetFreeDiskSpace(candidate ?? _installedDir),
                        }
                    );
                    break;

                case "install":
                    if (!_installing)
                    {
                        var dir =
                            root.TryGetProperty("installDir", out var d) ? d.GetString() : null;
                        var desktop =
                            !root.TryGetProperty("desktopShortcut", out var ds)
                            || ds.GetBoolean();
                        _ = RunInstallAsync(dir ?? _installedDir, desktop);
                    }
                    break;

                case "openLog":
                    if (!string.IsNullOrEmpty(_lastLogPath) && File.Exists(_lastLogPath))
                    {
                        Process.Start(
                            new ProcessStartInfo
                            {
                                FileName = "notepad.exe",
                                Arguments = $"\"{_lastLogPath}\"",
                                UseShellExecute = true,
                            }
                        );
                    }
                    break;

                case "finish":
                    var launch =
                        root.TryGetProperty("launchApp", out var la) && la.GetBoolean();
                    if (launch)
                    {
                        LaunchInstalledApp();
                    }
                    Close();
                    break;
            }
        }
        catch
        {
            // Ignora mensagens malformadas da UI.
        }
    }

    private void HandleBrowse(string? currentDir)
    {
        using var dlg = new FolderBrowserDialog
        {
            Description = "Selecione a pasta de instalação do TRSul CAD",
            UseDescriptionForTitle = true,
            ShowNewFolderButton = true,
        };

        var startDir = (currentDir ?? _installedDir).TrimEnd('\\', '/');
        if (Directory.Exists(startDir))
        {
            dlg.SelectedPath = startDir;
        }
        else
        {
            var parent = Path.GetDirectoryName(startDir);
            if (!string.IsNullOrEmpty(parent) && Directory.Exists(parent))
            {
                dlg.SelectedPath = parent;
            }
        }

        if (dlg.ShowDialog(this) == DialogResult.OK && !string.IsNullOrWhiteSpace(dlg.SelectedPath))
        {
            var chosen = dlg.SelectedPath.TrimEnd('\\', '/');
            if (!chosen.EndsWith("TRSul CAD", StringComparison.OrdinalIgnoreCase))
            {
                chosen = Path.Combine(chosen, "TRSul CAD");
            }
            _installedDir = chosen;
            PostMessage(
                new
                {
                    type = "dirSelected",
                    path = EnsureTrailingSeparator(chosen),
                    freeBytes = GetFreeDiskSpace(chosen),
                }
            );
        }
    }

    private async Task RunInstallAsync(string targetDir, bool desktopShortcut)
    {
        _installing = true;
        var cleanDir = targetDir.Trim().TrimEnd('\\', '/');
        if (string.IsNullOrWhiteSpace(cleanDir))
        {
            cleanDir = Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),
                "TRSul CAD"
            );
        }
        _installedDir = cleanDir;

        var etapas = new (int Pct, string Msg)[]
        {
            (10, $"Extraindo pacote TRSulCAD-{_version}-windows-x86_64.msi..."),
            (24, "Preparando diretório de destino e verificando permissões..."),
            (42, "Instalando núcleo CAD e biblioteca civil (trsul_civil_plugin.dll)..."),
            (60, "Configurando aba Usina, ícones técnicos SVG e atalhos (trsul.pgp)..."),
            (76, "Registrando associações .DWG/.DXF e miniaturas do Windows Explorer..."),
            (90, "Criando atalhos do Windows e atualizando registro do sistema..."),
        };

        try
        {
            PostMessage(new { type = "progress", pct = etapas[0].Pct, message = etapas[0].Msg });
            var msiPath = await Task.Run(ExtractEmbeddedMsi);
            if (msiPath is null)
            {
                PostMessage(
                    new
                    {
                        type = "installComplete",
                        success = false,
                        exitCode = -1,
                        errorMessage = "O pacote MSI interno não foi embutido neste executável.",
                    }
                );
                return;
            }

            _lastLogPath = Path.Combine(
                Path.GetTempPath(),
                $"TRSulCAD-install-{DateTime.Now:yyyyMMdd-HHmmss}.log"
            );

            var featureArgs = desktopShortcut
                ? "ADDLOCAL=Complete,DesktopShortcut"
                : "ADDLOCAL=Complete REMOVE=DesktopShortcut";

            var escapedDir = cleanDir.Replace("\"", string.Empty);
            var args =
                $"/i \"{msiPath}\" /qn /norestart /L*v \"{_lastLogPath}\" ALLUSERS=1 APPLICATIONROOTDIRECTORY=\"{escapedDir}\" {featureArgs}";

            var psi = new ProcessStartInfo
            {
                FileName = "msiexec.exe",
                Arguments = args,
                UseShellExecute = false,
                CreateNoWindow = true,
            };

            using var proc = Process.Start(psi);
            if (proc is null)
            {
                PostMessage(
                    new
                    {
                        type = "installComplete",
                        success = false,
                        exitCode = -2,
                        errorMessage = "Não foi possível iniciar o Windows Installer (msiexec.exe).",
                    }
                );
                return;
            }

            var stageIdx = 1;
            while (!proc.HasExited)
            {
                if (stageIdx < etapas.Length)
                {
                    var (pct, msg) = etapas[stageIdx];
                    PostMessage(new { type = "progress", pct, message = msg });
                    stageIdx++;
                }
                await Task.Delay(900);
            }

            await proc.WaitForExitAsync();
            var code = proc.ExitCode;
            var ok = code == 0 || code == 3010;

            if (ok)
            {
                PostMessage(
                    new
                    {
                        type = "progress",
                        pct = 100,
                        message = "Instalação concluída com sucesso.",
                    }
                );
                await Task.Delay(450);
                PostMessage(
                    new
                    {
                        type = "installComplete",
                        success = true,
                        exitCode = code,
                        installDir = EnsureTrailingSeparator(_installedDir),
                        rebootRequired = code == 3010,
                    }
                );
            }
            else
            {
                PostMessage(
                    new
                    {
                        type = "installComplete",
                        success = false,
                        exitCode = code,
                        logPath = _lastLogPath,
                        errorMessage = $"O Windows Installer retornou o código {code}. Verifique o log para detalhes.",
                    }
                );
            }
        }
        catch (Exception ex)
        {
            PostMessage(
                new
                {
                    type = "installComplete",
                    success = false,
                    exitCode = -3,
                    logPath = _lastLogPath,
                    errorMessage = $"Erro durante a instalação: {ex.Message}",
                }
            );
        }
        finally
        {
            _installing = false;
        }
    }

    private void LaunchInstalledApp()
    {
        try
        {
            var exePath = Path.Combine(_installedDir, "OpenCADStudio.exe");
            if (File.Exists(exePath))
            {
                Process.Start(
                    new ProcessStartInfo
                    {
                        FileName = exePath,
                        WorkingDirectory = _installedDir,
                        UseShellExecute = true,
                    }
                );
            }
        }
        catch
        {
            // Não impede o encerramento limpo do instalador.
        }
    }

    private string? ExtractEmbeddedMsi()
    {
        var asm = Assembly.GetExecutingAssembly();
        using var stream = asm.GetManifestResourceStream("TRSulSetup.payload.msi");
        if (stream is null)
        {
            return null;
        }
        Directory.CreateDirectory(_workDir);
        var msiPath = Path.Combine(_workDir, "TRSulCAD.msi");
        using var fs = File.Create(msiPath);
        stream.CopyTo(fs);
        return msiPath;
    }

    private static string LoadEmbeddedText(string resourceName)
    {
        var asm = Assembly.GetExecutingAssembly();
        using var stream =
            asm.GetManifestResourceStream(resourceName)
            ?? throw new InvalidOperationException($"Recurso embutido ausente: {resourceName}");
        using var reader = new StreamReader(stream, Encoding.UTF8);
        return reader.ReadToEnd();
    }

    private static long GetFreeDiskSpace(string path)
    {
        try
        {
            var root = Path.GetPathRoot(path);
            if (!string.IsNullOrWhiteSpace(root))
            {
                var drive = new DriveInfo(root);
                if (drive.IsReady)
                {
                    return drive.AvailableFreeSpace;
                }
            }
        }
        catch
        {
            // Ignora caminho inválido enquanto o usuário digita.
        }
        return -1;
    }

    private static string EnsureTrailingSeparator(string path)
    {
        if (string.IsNullOrEmpty(path))
        {
            return path;
        }
        return path.EndsWith('\\') ? path : path + "\\";
    }

    private void PostMessage(object payload)
    {
        if (_webView.CoreWebView2 is null || IsDisposed)
        {
            return;
        }
        var json = JsonSerializer.Serialize(payload);
        if (InvokeRequired)
        {
            BeginInvoke(() => _webView.CoreWebView2?.PostWebMessageAsJson(json));
        }
        else
        {
            _webView.CoreWebView2.PostWebMessageAsJson(json);
        }
    }

    private void CleanupTemp()
    {
        try
        {
            if (Directory.Exists(_workDir))
            {
                Directory.Delete(_workDir, recursive: true);
            }
        }
        catch
        {
            // Arquivos bloqueados pelo WebView2 serão removidos pelo Windows Temp.
        }
    }
}
