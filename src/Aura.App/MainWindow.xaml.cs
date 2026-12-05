using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Threading;
using Aura.App.Services;
using Aura.App.Tray;
using Aura.Core.Ipc;
using Application = System.Windows.Application;
using Brush = System.Windows.Media.Brush;
using Color = System.Windows.Media.Color;
using MessageBox = System.Windows.MessageBox;

namespace Aura.App;

public partial class MainWindow : Window
{
    private const int SampleCount = 60;

    private readonly DaemonClient _daemon = new();
    private readonly Queue<double> _cpuHistory = new();
    private readonly CancellationTokenSource _cts = new();
    private readonly DispatcherTimer _timer = new() { Interval = TimeSpan.FromSeconds(1) };

    private TrayIcon? _tray;
    private AuraStatus? _last;
    private bool _polling;
    private bool _suppressMode;
    private bool _exiting;

    public MainWindow()
    {
        InitializeComponent();

        _tray = new TrayIcon(ShowPanel, TogglePause, ExitApp);
        Loaded += OnLoaded;
        Closing += OnClosing;
    }

    private void OnLoaded(object sender, RoutedEventArgs e)
    {
        ApplyWindowsLook();

        _timer.Tick += async (_, _) => await PollAsync();
        _timer.Start();
        _ = PollAsync();

        // Con la ventana oculta solo se refresca lo justo para la bandeja: el panel no debe
        // costar batería cuando nadie lo mira.
        IsVisibleChanged += (_, _) => _timer.Interval = IsVisible
            ? TimeSpan.FromSeconds(1)
            : TimeSpan.FromSeconds(4);
    }

    private async Task PollAsync()
    {
        if (_polling) return;
        _polling = true;

        try
        {
            var status = await _daemon.PollAsync(_cts.Token);
            if (status is null) ShowOffline();
            else Render(status);
        }
        catch (OperationCanceledException)
        {
            // La ventana se está cerrando.
        }
        catch
        {
            ShowOffline();
        }
        finally
        {
            _polling = false;
        }
    }

    private void Render(AuraStatus status)
    {
        _last = status;

        var charging = string.Equals(status.Source, "Ac", StringComparison.OrdinalIgnoreCase);
        var source = charging ? "Enchufado" : "Batería";

        Ring.Percent = status.BatteryPercent;
        Ring.Charging = charging;
        RingPercent.Text = status.BatteryPercent >= 0 ? status.BatteryPercent.ToString() : "—";
        SourceText.Text = charging ? "Alimentación de red" : "Batería";

        WattsText.Text = charging ? "Enchufado" : status.Watts is double watts ? $"{watts:0.0} W" : "— W";
        AutonomyText.Text = status.ProjectedHours is double hours && !charging
            ? $"autonomía {FormatHours(hours)}"
            : charging ? "sin consumo de batería" : "autonomía —";

        HealthText.Text = status.RemainingMwh is int remaining && status.FullChargeMwh is int full && full > 0
            ? $"{remaining / 1000.0:0.0} Wh · {100.0 * remaining / full:0} % salud"
            : " ";

        SetMode(status.Mode);
        ProfileText.Text = status.Profile switch
        {
            "Performance" => "Rendimiento",
            "Balanced" => "Equilibrado",
            _ => "Eco"
        };

        FluidityText.Text = status.Fluidity switch
        {
            "Critical" => "crítica",
            "Elevated" => "alta",
            _ => "normal"
        };
        FluidityText.Foreground = status.Fluidity switch
        {
            "Critical" => (Brush)FindResource("Bad"),
            "Elevated" => (Brush)FindResource("Warn"),
            _ => (Brush)FindResource("Good")
        };

        var pressure = new List<string>();
        if (status.QueueLength is double queue) pressure.Add($"cola {queue:0.0}");
        if (status.DpcPercent is double dpc) pressure.Add($"DPC {dpc:0.0} %");
        PressureText.Text = pressure.Count > 0 ? string.Join(" · ", pressure) : "";

        ForegroundText.Text = status.ForegroundPid > 0
            ? $"{status.ForegroundName ?? "proceso"} · {status.ForegroundPid}"
            : "—";

        BrightnessText.Text = status.BrightnessPercent >= 0 ? $"{status.BrightnessPercent} %" : "—";

        ThermalText.Text = !status.ThermalKnown
            ? "sin muestra"
            : status.ThermalThrottling ? "limitando" : "sin limitación";
        ThermalText.Foreground = status.ThermalThrottling
            ? (Brush)FindResource("Bad")
            : (Brush)FindResource("Text");

        UptimeText.Text = $"Daemon activo {FormatDuration(TimeSpan.FromSeconds(status.DaemonUptimeSeconds))}";

        ConnectionDot.Fill = (Brush)FindResource("Good");
        ConnectionText.Text = "Daemon conectado";

        _cpuHistory.Enqueue(status.CpuTotalPercent);
        while (_cpuHistory.Count > SampleCount) _cpuHistory.Dequeue();
        CpuText.Text = $"{status.CpuTotalPercent:0} %";
        CpuSpark.Set(_cpuHistory.ToArray(), 100);

        _tray?.Update(
            $"Aura · {ModeLabel(status.Mode)} · {source} · {status.BatteryPercent} %",
            status.BatteryPercent,
            status.Mode == "Pause");
    }

    private void ShowOffline()
    {
        ConnectionDot.Fill = (Brush)FindResource("Warn");
        ConnectionText.Text = "Sin conexión con el daemon";
        SourceText.Text = "Daemon no disponible";
        WattsText.Text = "— W";
        AutonomyText.Text = "autonomía —";
        _tray?.Update("Aura · sin conexión", 0, true);
    }

    private void SetMode(string mode)
    {
        _suppressMode = true;
        ModeAuto.IsChecked = mode == "Auto";
        ModePerformance.IsChecked = mode == "Performance";
        ModeEco.IsChecked = mode == "Eco";
        ModePause.IsChecked = mode == "Pause";
        _suppressMode = false;
    }

    private async void Mode_Click(object sender, RoutedEventArgs e)
    {
        if (_suppressMode || sender is not FrameworkElement element || element.Tag is not string mode) return;

        var status = await _daemon.SetModeAsync(mode, _cts.Token);
        if (status is null) ShowOffline();
        else Render(status);
    }

    private void TogglePause()
    {
        var target = _last?.Mode == "Pause" ? "Auto" : "Pause";
        _ = ChangeModeFromTrayAsync(target);
    }

    private async Task ChangeModeFromTrayAsync(string mode)
    {
        var status = await _daemon.SetModeAsync(mode, _cts.Token);
        if (status is null) ShowOffline();
        else Render(status);
    }

    private void Bench_Click(object sender, RoutedEventArgs e)
    {
        var cli = CliPath();
        if (cli is null)
        {
            MessageBox.Show(this, "No encuentro Aura.exe. Instálalo o ejecuta el panel desde el repositorio.",
                "Aura", MessageBoxButton.OK, MessageBoxImage.Information);
            return;
        }

        Process.Start(new ProcessStartInfo(cli, "bench cpu") { UseShellExecute = true });
    }

    private void Log_Click(object sender, RoutedEventArgs e)
    {
        var folder = Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData), "Aura", "logs");

        if (!Directory.Exists(folder)) Directory.CreateDirectory(folder);
        Process.Start(new ProcessStartInfo("explorer.exe", $"\"{folder}\"") { UseShellExecute = true });
    }

    private void Restore_Click(object sender, RoutedEventArgs e)
    {
        var confirmation = MessageBox.Show(this,
            "Restaurar deja el equipo como antes de Aura: plan de energía, overlay, brillo y suspensión.\n\n" +
            "El daemon se detendrá. ¿Continuar?",
            "Restaurar Aura", MessageBoxButton.YesNo, MessageBoxImage.Warning, MessageBoxResult.No);

        if (confirmation != MessageBoxResult.Yes) return;

        var cli = CliPath();
        if (cli is null)
        {
            MessageBox.Show(this, "No encuentro Aura.exe para restaurar.", "Aura",
                MessageBoxButton.OK, MessageBoxImage.Error);
            return;
        }

        try
        {
            Process.Start(new ProcessStartInfo(cli, "restore") { UseShellExecute = true, Verb = "runas" });
        }
        catch (System.ComponentModel.Win32Exception)
        {
            // UAC cancelado: no se hace nada.
        }
    }

    private static string? CliPath()
    {
        var installed = Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles), "Aura", "Aura.exe");
        if (File.Exists(installed)) return installed;

        var sibling = Path.Combine(AppContext.BaseDirectory, "Aura.exe");
        if (File.Exists(sibling)) return sibling;

        var development = Path.GetFullPath(Path.Combine(
            AppContext.BaseDirectory, "..", "..", "..", "..", "..", "artifacts", "publish", "Aura.Cli.exe"));
        return File.Exists(development) ? development : null;
    }

    private void ApplyWindowsLook()
    {
        try
        {
            var handle = new WindowInteropHelper(this).Handle;
            var dark = 1;
            DwmSetWindowAttribute(handle, 20, ref dark, sizeof(int));

            var mica = 2;
            if (DwmSetWindowAttribute(handle, 38, ref mica, sizeof(int)) == 0)
                Background = new SolidColorBrush(Color.FromArgb(0xE6, 0x12, 0x14, 0x17));
        }
        catch
        {
            // Windows 10 o DWM sin Mica: se queda el fondo sólido.
        }
    }

    private void ShowPanel()
    {
        Show();
        WindowState = WindowState.Normal;
        Activate();
    }

    private void OnClosing(object? sender, System.ComponentModel.CancelEventArgs e)
    {
        if (_exiting) return;

        e.Cancel = true;
        Hide();
    }

    private void ExitApp()
    {
        _exiting = true;
        _timer.Stop();
        _cts.Cancel();
        _tray?.Dispose();
        _daemon.Dispose();
        Close();
        Application.Current.Shutdown();
    }

    private static string ModeLabel(string mode) => mode switch
    {
        "Performance" => "Rendimiento",
        "Eco" => "Eco",
        "Pause" => "Pausa",
        _ => "Auto"
    };

    private static string FormatHours(double hours)
    {
        var span = TimeSpan.FromHours(hours);
        return span.TotalHours >= 1
            ? $"{span.Hours} h {span.Minutes:00} min"
            : $"{span.Minutes} min";
    }

    private static string FormatDuration(TimeSpan span)
        => span.TotalHours >= 1 ? $"{(int)span.TotalHours} h {span.Minutes} min" : $"{span.Minutes} min";

    [DllImport("dwmapi.dll")]
    private static extern int DwmSetWindowAttribute(IntPtr hwnd, int attribute, ref int value, int size);
}
