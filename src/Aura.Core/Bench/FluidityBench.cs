using System.Diagnostics;
using Aura.Core.Actuators;
using Aura.Core.Interop;
using Aura.Core.Sensors;

namespace Aura.Core.Bench;

public sealed record FluidityPhaseResult(
    string Phase,
    bool Throttled,
    int Workers,
    double? MeanWatts,
    int WattSamples,
    double P50Ms,
    double P95Ms,
    double P99Ms,
    double StutterPercent,
    double QueueMean,
    double QueueP95,
    double DpcMeanPercent,
    double LoadCores,
    int Alive,
    double? CapacityWatts);

/// <summary>
/// Mide el efecto de domesticar el fondo: misma carga, misma ventana, con y sin EcoQoS.
///
/// Alterna las fases (sin · con · sin · con) para cancelar la deriva térmica y de fondo del sistema.
/// Usa la misma actuación que el gobernador (<see cref="EcoQosActuator"/>), no una aproximación.
///
/// Los procesos de carga son instancias de este mismo ejecutable con el comando interno
/// <c>burn</c>, así que el banco no depende de Node ni de nada instalado.
/// </summary>
public static class FluidityBench
{
    /// <summary>Ciclo de trabajo de cada proceso de carga: 30 ms activo por 20 ms de descanso.</summary>
    private const string WorkerArguments = "burn 30 20";

    public static async Task<IReadOnlyList<FluidityPhaseResult>> RunAsync(
        int workers,
        TimeSpan window,
        Action<string>? progress,
        CancellationToken ct)
    {
        var exe = Environment.ProcessPath
            ?? throw new InvalidOperationException("No se puede resolver la ruta del ejecutable.");

        // Resolución de 1 ms solo para este proceso: sin ella Sleep(10) se cuantiza a 15,6 ms y
        // la sonda mediría el temporizador de Windows en vez de la contención real.
        NativeMethods.timeBeginPeriod(1);

        var eco = new EcoQosActuator();
        var pressure = new PressureSensor();
        pressure.EnsureOpen();

        // La cola tarda ~6 s en abrirse en este equipo: se espera antes de medir para no
        // atribuirle a la carga el calentamiento del instrumento.
        var warmupDeadline = DateTimeOffset.Now.AddSeconds(15);
        while (DateTimeOffset.Now < warmupDeadline && pressure.Current.QueueLength is null)
        {
            ct.ThrowIfCancellationRequested();
            await Task.Delay(250, ct).ConfigureAwait(false);
        }

        var children = new List<Process>(workers);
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

            // Dejar que arranquen y que la carga se estabilice antes de la primera ventana.
            await Task.Delay(TimeSpan.FromSeconds(4), ct).ConfigureAwait(false);

            var results = new List<FluidityPhaseResult>(4);
            var phases = new[] { false, true, false, true };

            for (var i = 0; i < phases.Length; i++)
            {
                ct.ThrowIfCancellationRequested();
                var throttled = phases[i];
                var name = throttled ? "domesticado" : "libre";

                foreach (var child in children)
                    eco.TrySet(child.Id, throttled);

                // Un segundo para que la actuación surta efecto antes de medir.
                await Task.Delay(TimeSpan.FromSeconds(1), ct).ConfigureAwait(false);

                progress?.Invoke($"Fase {i + 1}/4 · {name} · {children.Count} procesos · {window.TotalSeconds:0} s");
                var result = Measure(name, throttled, children, window, pressure, progress, ct);
                results.Add(result);
                AppendPhase(result);

                foreach (var child in children)
                    eco.TrySet(child.Id, false);
            }

            return results;
        }
        finally
        {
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

    private static FluidityPhaseResult Measure(
        string phase,
        bool throttled,
        List<Process> children,
        TimeSpan window,
        PressureSensor pressure,
        Action<string>? progressDetail,
        CancellationToken ct)
    {
        var rate = new BatteryRateSensor();
        var capacity = new BatteryCapacitySensor();
        var capacityStart = capacity.ReadRemainingCapacityMwh();

        var loadStart = TotalCpuSeconds(children);
        var aliveStart = AliveCount(children);
        var overshoots = new List<double>((int)(window.TotalSeconds * 100));
        var watts = new List<double>();
        var queues = new List<double>();
        var dpcs = new List<double>();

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
                if (rate.ReadDischargeRateMw() is int mw && mw > 0) watts.Add(mw / 1000.0);

                var sample = pressure.Current;
                if (sample.QueueLength is double q) queues.Add(q);
                if (sample.DpcPercent is double d) dpcs.Add(d);
            }
        }

        var capacityEnd = capacity.ReadRemainingCapacityMwh();
        double? capacityWatts = null;
        if (capacityStart is int startMwh && capacityEnd is int endMwh && startMwh > endMwh)
        {
            var hours = window.TotalSeconds / 3600.0;
            capacityWatts = Math.Round((startMwh - endMwh) / 1000.0 / hours, 2);
        }

        var loadEnd = TotalCpuSeconds(children);
        var loadCores = (loadEnd - loadStart) / Math.Max(0.001, window.TotalSeconds);
        var aliveEnd = AliveCount(children);

        if (progressDetail is not null)
            progressDetail($"{phase}: cpu {loadStart:0.0}->{loadEnd:0.0} s · vivos {aliveStart}->{aliveEnd}");

        return new FluidityPhaseResult(
            phase,
            throttled,
            children.Count,
            watts.Count == 0 ? null : Math.Round(watts.Average(), 2),
            watts.Count,
            Math.Round(Percentile(overshoots, 0.50), 2),
            Math.Round(Percentile(overshoots, 0.95), 2),
            Math.Round(Percentile(overshoots, 0.99), 2),
            Math.Round(overshoots.Count == 0 ? 0 : 100.0 * overshoots.Count(v => v > 25) / overshoots.Count, 2),
            Math.Round(queues.Count == 0 ? 0 : queues.Average(), 2),
            Math.Round(Percentile(queues, 0.95), 2),
            Math.Round(dpcs.Count == 0 ? 0 : dpcs.Average(), 2),
            Math.Round(loadCores, 1),
            aliveEnd,
            capacityWatts);
    }

    /// <summary>Una línea por fase en el directorio de datos: una interrupción no pierde lo medido.</summary>
    private static void AppendPhase(FluidityPhaseResult result)
    {
        try
        {
            var directory = StoragePaths.EnsureDirectory(StoragePaths.BenchDirectory);
            var line = System.Text.Json.JsonSerializer.Serialize(result);
            File.AppendAllText(Path.Combine(directory, "fluidity.jsonl"), line + Environment.NewLine);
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

    /// <summary>CPU consumida por la carga hasta ahora. Sirve para demostrar que la carga existió.</summary>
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

    /// <summary>
    /// Compara las fases emparejadas. Devuelve null si no hay al menos una pareja válida.
    /// Negativo en vatios y en latencia = el fondo domesticado deja el equipo mejor.
    /// </summary>
    public static (double? Watts, double? P95Ms, int Pairs) Compare(IReadOnlyList<FluidityPhaseResult> results)
    {
        double watts = 0, p95 = 0;
        var pairs = 0;

        for (var i = 0; i + 1 < results.Count; i += 2)
        {
            var free = results[i];
            var tame = results[i + 1];
            if (free.Throttled || !tame.Throttled) continue;
            var freeW = free.CapacityWatts ?? free.MeanWatts;
            var tameW = tame.CapacityWatts ?? tame.MeanWatts;
            if (freeW is not double fw || tameW is not double tw) continue;

            watts += tw - fw;
            p95 += tame.P95Ms - free.P95Ms;
            pairs++;
        }

        return pairs == 0 ? (null, null, 0) : (Math.Round(watts / pairs, 2), Math.Round(p95 / pairs, 2), pairs);
    }
}