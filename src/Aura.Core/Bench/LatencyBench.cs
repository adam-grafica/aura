using System.Diagnostics;
using Aura.Core.Interop;
using Aura.Core.Sensors;

namespace Aura.Core.Bench;

public sealed record LatencyPhaseResult(
    string Phase,
    string Priority,
    double P50Ms,
    double P95Ms,
    double P99Ms,
    double StutterPercent,
    double QueueMean,
    double LoadCores,
    int Alive);

public sealed record SpawnGateResult(int Requested, int Completed, double MedianMs, double WorstMs);

/// <summary>Nivel de prioridad que se prueba contra Normal.</summary>
public enum LatencyBoost { AboveNormal, High }

public static class LatencyBoostLabels
{
    public static string Of(LatencyBoost boost) => boost == LatencyBoost.High ? "alta" : "sobre-normal";
}

/// <summary>
/// Banco de latencia del primer plano: mantiene el procesador saturado con carga de fondo y mide
/// la latencia de planificación del proceso que ejecuta el banco, alternando su prioridad.
///
/// La sonda es un Sleep(10) cronometrado: mide cuanto tarda Windows en devolver el turno, que es
/// el componente del "se siente lento" con el fondo ocupado. No mide el compositor ni el input real;
/// se llama por su nombre para no vender mas de lo que mide.
///
/// El arranque de procesos se mide aparte, sin carga, como puerta de salud: si empeora respecto a
/// una corrida anterior, algo se rompio aunque la latencia siga bien.
/// </summary>
public static class LatencyBench
{
    private const string WorkerArguments = "burn 30 20";

    /// <summary>Umbral de tirón: por encima de 25 ms un parpadeo de interfaz se nota.</summary>
    private const double StutterMs = 25;

    /// <summary>Mejora mínima para aceptar una palanca de prioridad.</summary>
    public const double AcceptancePercent = 5.0;

    /// <summary>Lanzamientos del propio ejecutable con el comando de versión, sin carga.</summary>
    public static async Task<SpawnGateResult?> MeasureSpawnAsync(int count, CancellationToken ct)
    {
        if (count <= 0) return null;

        var exe = Environment.ProcessPath;
        if (exe is null) return null;

        var times = new List<double>(count);
        for (var i = 0; i < count; i++)
        {
            ct.ThrowIfCancellationRequested();

            var start = new ProcessStartInfo(exe, "version")
            {
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardOutput = true,
                WorkingDirectory = Path.GetTempPath()
            };

            var watch = Stopwatch.StartNew();
            using var child = Process.Start(start);
            if (child is null) continue;

            var finished = child.WaitForExit(10_000);
            await child.StandardOutput.ReadToEndAsync(ct).ConfigureAwait(false);
            watch.Stop();

            if (finished) times.Add(watch.Elapsed.TotalMilliseconds);

            // Un respiro entre lanzamientos para que el sistema de archivos no arrastre la caché
            // del anterior y las cinco medidas sean comparables.
            await Task.Delay(250, ct).ConfigureAwait(false);
        }

        if (times.Count == 0) return null;

        return new SpawnGateResult(
            count,
            times.Count,
            Math.Round(Percentile(times, 0.50), 1),
            Math.Round(times.Max(), 1));
    }

    public static async Task<IReadOnlyList<LatencyPhaseResult>> RunAsync(
        int workers,
        TimeSpan window,
        LatencyBoost boost,
        Action<string>? progress,
        CancellationToken ct)
    {
        var exe = Environment.ProcessPath
            ?? throw new InvalidOperationException("No se puede resolver la ruta del ejecutable.");

        // Sin resolución de 1 ms, Sleep(10) se cuantiza a 15,6 ms y la sonda mediría el temporizador.
        NativeMethods.timeBeginPeriod(1);

        var pressure = new PressureSensor();
        pressure.EnsureOpen();

        var warmupDeadline = DateTimeOffset.Now.AddSeconds(15);
        while (DateTimeOffset.Now < warmupDeadline && pressure.Current.QueueLength is null)
        {
            ct.ThrowIfCancellationRequested();
            await Task.Delay(250, ct).ConfigureAwait(false);
        }

        var children = new List<Process>(workers);
        var self = NativeMethods.GetCurrentProcess();
        var originalPriority = NativeMethods.GetPriorityClass(self);
        if (originalPriority == 0) originalPriority = NativeMethods.NormalPriorityClass;

        try
        {
            for (var i = 0; i < workers; i++)
            {
                var child = Process.Start(new ProcessStartInfo(exe, $"{WorkerArguments} {Environment.ProcessId}")
                {
                    UseShellExecute = false,
                    CreateNoWindow = true,
                    WorkingDirectory = Path.GetTempPath()
                });

                if (child is not null) children.Add(child);
            }

            if (children.Count == 0)
                throw new InvalidOperationException("No se pudo lanzar ningún proceso de carga.");

            await Task.Delay(TimeSpan.FromSeconds(4), ct).ConfigureAwait(false);

            var results = new List<LatencyPhaseResult>(4);
            var phases = new[] { false, true, false, true };

            for (var i = 0; i < phases.Length; i++)
            {
                ct.ThrowIfCancellationRequested();

                var high = phases[i];
                var className = high
                    ? (boost == LatencyBoost.High ? NativeMethods.HighPriorityClass : NativeMethods.AboveNormalPriorityClass)
                    : NativeMethods.NormalPriorityClass;
                NativeMethods.SetPriorityClass(self, className);

                await Task.Delay(TimeSpan.FromSeconds(1), ct).ConfigureAwait(false);

                var name = high ? LatencyBoostLabels.Of(boost) : "normal";
                progress?.Invoke($"Fase {i + 1}/4 · prioridad {name} · {children.Count} procesos · {window.TotalSeconds:0} s");

                var result = Measure(name, name, children, window, pressure, ct);
                results.Add(result);
                AppendPhase(result);
            }

            return results;
        }
        finally
        {
            NativeMethods.SetPriorityClass(self, originalPriority);
            NativeMethods.timeEndPeriod(1);

            foreach (var child in children)
            {
                try
                {
                    if (!child.HasExited) child.Kill(entireProcessTree: true);
                }
                catch
                {
                    // El proceso ya terminó.
                }
                finally
                {
                    child.Dispose();
                }
            }
        }
    }

    private static LatencyPhaseResult Measure(
        string phase,
        string priority,
        List<Process> children,
        TimeSpan window,
        PressureSensor pressure,
        CancellationToken ct)
    {
        var loadStart = TotalCpuSeconds(children);
        var aliveStart = AliveCount(children);
        var overshoots = new List<double>((int)(window.TotalSeconds * 100));
        var queues = new List<double>();

        var elapsed = Stopwatch.StartNew();
        var nextSample = TimeSpan.Zero;

        while (elapsed.Elapsed < window)
        {
            ct.ThrowIfCancellationRequested();

            var watch = Stopwatch.StartNew();
            Thread.Sleep(10);
            watch.Stop();
            overshoots.Add(Math.Max(0, watch.Elapsed.TotalMilliseconds - 10));

            if (elapsed.Elapsed >= nextSample)
            {
                nextSample += TimeSpan.FromSeconds(5);
                if (pressure.Current.QueueLength is double q) queues.Add(q);
            }
        }

        var loadEnd = TotalCpuSeconds(children);
        var loadCores = (loadEnd - loadStart) / Math.Max(0.001, window.TotalSeconds);

        return new LatencyPhaseResult(
            phase,
            priority,
            Math.Round(Percentile(overshoots, 0.50), 2),
            Math.Round(Percentile(overshoots, 0.95), 2),
            Math.Round(Percentile(overshoots, 0.99), 2),
            Math.Round(overshoots.Count == 0 ? 0 : 100.0 * overshoots.Count(v => v > StutterMs) / overshoots.Count, 2),
            Math.Round(queues.Count == 0 ? 0 : queues.Average(), 1),
            Math.Round(loadCores, 1),
            AliveCount(children));
    }

    /// <summary>
    /// Compara las fases emparejadas (normal · elevada). Devuelve la mejora porcentual del p95 y la
    /// variación de carga del fondo: si la prioridad alta frena el fondo, el efecto no es gratis.
    /// </summary>
    public static (double? P95ImprovementPercent, double? LoadDeltaCores, int Pairs) Compare(
        IReadOnlyList<LatencyPhaseResult> results)
    {
        double improvement = 0;
        var loadDelta = 0.0;
        var pairs = 0;

        for (var i = 0; i + 1 < results.Count; i += 2)
        {
            var normal = results[i];
            var high = results[i + 1];
            if (normal.Priority != "normal" || high.Priority == "normal") continue;
            if (normal.P95Ms <= 0) continue;

            improvement += 100.0 * (normal.P95Ms - high.P95Ms) / normal.P95Ms;
            loadDelta += high.LoadCores - normal.LoadCores;
            pairs++;
        }

        if (pairs == 0) return (null, null, 0);

        return (Math.Round(improvement / pairs, 1), Math.Round(loadDelta / pairs, 2), pairs);
    }

    /// <summary>Veredicto explícito: mejora suficiente y sin hambre del fondo.</summary>
    public static bool Accept(double? improvementPercent, double? loadDeltaCores)
        => improvementPercent is double improvement
           && improvement >= AcceptancePercent
           && (loadDeltaCores is not double delta || delta >= -0.5);

    private static void AppendPhase(LatencyPhaseResult result)
    {
        try
        {
            var directory = StoragePaths.EnsureDirectory(StoragePaths.BenchDirectory);
            var line = System.Text.Json.JsonSerializer.Serialize(result);
            File.AppendAllText(Path.Combine(directory, "latency.jsonl"), line + Environment.NewLine);
        }
        catch
        {
            // El banco no debe fallar por no poder guardar el registro.
        }
    }

    private static int AliveCount(List<Process> children)
    {
        var alive = 0;
        foreach (var child in children)
        {
            try { if (!child.HasExited) alive++; } catch { }
        }

        return alive;
    }

    private static double TotalCpuSeconds(List<Process> children)
    {
        var total = 0.0;
        foreach (var child in children)
        {
            try
            {
                if (!child.HasExited) total += child.TotalProcessorTime.TotalSeconds;
            }
            catch
            {
                // Proceso terminado o inaccesible: no suma.
            }
        }

        return total;
    }

    private static double Percentile(List<double> values, double percentile)
    {
        if (values.Count == 0) return 0;
        var sorted = values.OrderBy(value => value).ToArray();
        return sorted[Math.Min(sorted.Length - 1, (int)Math.Floor(sorted.Length * percentile))];
    }
}
