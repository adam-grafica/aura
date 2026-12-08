using System.Diagnostics;
using Aura.Core.Actuators;
using Aura.Core.Governance;

namespace Aura.Core.Corpus;

/// <summary>Coste medido de una grabación: CPU propia, reloj y tamaño del archivo.</summary>
public sealed record CorpusRunReport(
    string Path,
    string Sha256,
    long Bytes,
    int Samples,
    double WallSeconds,
    double CpuSeconds,
    int ActiveProcessors,
    IReadOnlyList<KeyValuePair<PowerSource, int>> Sources,
    CorpusCaptureCost Breakdown)
{
    /// <summary>Porcentaje de un núcleo (1 % = 10 ms de CPU por segundo).</summary>
    public double CpuPercentOfCore => WallSeconds <= 0 ? 0 : CpuSeconds * 100.0 / WallSeconds;

    /// <summary>Porcentaje del equipo completo, útil para comparar con el Administrador de tareas.</summary>
    public double CpuPercentOfMachine => ActiveProcessors <= 0 ? 0 : CpuPercentOfCore / ActiveProcessors;

    public double MillisecondsPerSample => Samples <= 0 ? 0 : WallSeconds * 1000.0 / Samples;

    public double SamplesPerSecond => WallSeconds <= 0 ? 0 : Samples / WallSeconds;
}

/// <summary>
/// Coste de la grabación desglosado por fase, medido con el tiempo de CPU del propio proceso
/// (lo mismo que muestra el Administrador de tareas). El reloj de pared no sirve para atribuir
/// coste: en un equipo ocupado infla cualquier medida.
/// </summary>
public sealed record CorpusCaptureCost(
    double SensorSeconds,
    double ContextSeconds,
    double TickSeconds,
    double OtherSeconds,
    double WallSeconds);

/// <summary>Resultado en memoria de una captura: cabecera y muestras, en orden.</summary>
public sealed record CorpusCapture(CorpusHeader Header, IReadOnlyList<CorpusSample> Samples, CorpusCaptureCost Cost);

/// <summary>
/// Graba el corpus de paridad a 1 Hz con los mismos sensores y el mismo gobernador que el daemon,
/// pero con <see cref="DryRunActuator"/>: no toca el sistema. Sin mutex y sin pipe, así que puede
/// convivir con el Aura instalado.
/// </summary>
public sealed class CorpusRecorder
{
    private readonly AuraConfig _config;
    private readonly ISensorSource _sensors;
    private readonly IClock _clock;
    private readonly IJournal _journal;
    private readonly string _aura;
    private readonly string _auraVersion;
    private readonly FixedSensorSource _fixed = new();
    private readonly FixedClock _tickClock = new();

    public CorpusRecorder(
        AuraConfig config,
        ISensorSource sensors,
        IClock? clock = null,
        string aura = "Aura",
        string auraVersion = "0.0.1",
        IJournal? journal = null)
    {
        config.Validate();
        _config = config;
        _sensors = sensors;
        _clock = clock ?? new SystemClock();
        _aura = aura;
        _auraVersion = auraVersion;
        _journal = journal ?? new NullJournal();
    }

    /// <summary>Graba <paramref name="seconds"/> segundos a <paramref name="hz"/> muestras por segundo.</summary>
    public async Task<CorpusRunReport> RunAsync(string path, int seconds, int hz, CancellationToken ct)
    {
        if (seconds <= 0) throw new ArgumentOutOfRangeException(nameof(seconds), "La duración debe ser positiva.");
        if (hz <= 0) throw new ArgumentOutOfRangeException(nameof(hz), "La frecuencia debe ser positiva.");

        var samples = Math.Max(1, (int)Math.Round(seconds * (double)hz));
        var header = CorpusHeader.Capture(
            _config,
            _aura,
            _auraVersion,
            DateTimeOffset.Now,
            hz,
            "Corpus de paridad: sensores + decisión del Governor con DryRunActuator. Sin mutex, sin pipe, sin escrituras al sistema.");

        var process = Process.GetCurrentProcess();
        process.Refresh();
        var cpuStart = process.TotalProcessorTime;
        var watch = Stopwatch.StartNew();

        CorpusCapture capture;
        using (var writer = CorpusFormat.CreateWriter(path))
        {
            CorpusFormat.WriteHeader(writer, header);
            capture = await CaptureAsync(header, samples, hz, paced: true, writer, ct).ConfigureAwait(false);
        }

        watch.Stop();
        process.Refresh();
        var cpu = process.TotalProcessorTime - cpuStart;

        var sources = capture.Samples
            .GroupBy(sample => sample.ToSnapshot().Source)
            .Select(group => new KeyValuePair<PowerSource, int>(group.Key, group.Count()))
            .ToArray();

        return new CorpusRunReport(
            Path.GetFullPath(path),
            CorpusFormat.Sha256File(path),
            new FileInfo(path).Length,
            capture.Samples.Count,
            watch.Elapsed.TotalSeconds,
            cpu.TotalSeconds,
            Environment.ProcessorCount,
            sources,
            capture.Cost);
    }

    /// <summary>
    /// Bucle de muestreo. <paramref name="sink"/> permite escribir cada muestra según se produce
    /// (así un corte no pierde lo grabado); las pruebas lo omiten y trabajan con la lista.
    /// </summary>
    public async Task<CorpusCapture> CaptureAsync(
        CorpusHeader header,
        int samples,
        int hz,
        bool paced,
        StreamWriter? sink,
        CancellationToken ct)
    {
        header.Config.Validate();

        var actuator = new DryRunActuator();
        var governor = new Governor(header.Config, _fixed, actuator, _tickClock, _journal, NullEcoQosCoordinator.Instance);
        var result = new List<CorpusSample>(samples);
        var schedule = Stopwatch.StartNew();

        // El contador de CPU del proceso tiene granularidad de ~15,6 ms, así que solo se usa
        // sumado sobre toda la grabación: por muestra daría ceros y picos sin significado.
        var self = Process.GetCurrentProcess();
        double Cpu() { self.Refresh(); return self.TotalProcessorTime.TotalSeconds; }
        var sensorCpu = 0.0;
        var contextCpu = 0.0;
        var tickCpu = 0.0;
        var cpuAtStart = Cpu();

        for (var i = 0; i < samples; i++)
        {
            if (paced && i > 0)
            {
                var dueMs = i * 1000.0 / hz;
                var wait = dueMs - schedule.Elapsed.TotalMilliseconds;
                if (wait > 1)
                {
                    try
                    {
                        await Task.Delay(TimeSpan.FromMilliseconds(wait), ct).ConfigureAwait(false);
                    }
                    catch (OperationCanceledException)
                    {
                        break;
                    }
                }
            }

            if (ct.IsCancellationRequested) break;

            var at = _clock.Now;
            _tickClock.Now = at;

            var cpuBeforeSensor = Cpu();
            var sensorWatch = Stopwatch.StartNew();
            SensorSnapshot snapshot;
            List<string>? errors = null;
            try
            {
                snapshot = _sensors.Read();
            }
            catch (Exception ex)
            {
                // Un sensor caído no detiene la grabación: se anota y se decide con lo que hay.
                snapshot = CorpusSensors.Empty;
                errors = new List<string> { $"{ex.GetType().Name}: {ex.Message}" };
            }

            sensorWatch.Stop();
            var cpuAfterSensor = Cpu();

            var (foregroundExe, processCount) = ReadContext(snapshot);
            var cpuAfterContext = Cpu();
            var modeBefore = governor.Mode;
            var callsBefore = actuator.Calls.Count;

            var tickWatch = Stopwatch.StartNew();
            _fixed.Snapshot = snapshot;
            await governor.TickAsync(ct).ConfigureAwait(false);
            tickWatch.Stop();
            var cpuAfterTick = Cpu();

            sensorCpu += cpuAfterSensor - cpuBeforeSensor;
            contextCpu += cpuAfterContext - cpuAfterSensor;
            tickCpu += cpuAfterTick - cpuAfterContext;

            var calls = actuator.Calls.Skip(callsBefore).ToArray();
            var sample = new CorpusSample
            {
                I = i,
                At = at,
                Input = new CorpusInput { Mode = modeBefore },
                // Sensor caído = sensores desconocidos (null), pero el tick se decide con el
                // marcador de "sin datos" y queda registrado en Errors.
                Sensors = errors is null ? CorpusSensors.From(snapshot, foregroundExe, processCount) : null,
                Decision = CorpusDecision.From(governor.LastDecision, calls),
                Cost = new CorpusSampleCost
                {
                    SensorMs = Math.Round(sensorWatch.Elapsed.TotalMilliseconds, 3),
                    TickMs = Math.Round(tickWatch.Elapsed.TotalMilliseconds, 3)
                },
                Errors = errors
            };

            result.Add(sample);
            if (sink is not null) CorpusFormat.WriteSample(sink, sample);
        }

        var wall = schedule.Elapsed.TotalSeconds;
        var loopCpu = Cpu() - cpuAtStart;
        var measured = sensorCpu + contextCpu + tickCpu;
        return new CorpusCapture(
            header,
            result,
            new CorpusCaptureCost(sensorCpu, contextCpu, tickCpu, Math.Max(0, loopCpu - measured), wall));
    }

    /// <summary>Contexto legible del primer plano y del número de procesos. No decide nada.</summary>
    private static (string? ForegroundExe, int? ProcessCount) ReadContext(SensorSnapshot snapshot)
    {
        string? foregroundExe = null;
        if (snapshot.ForegroundPid > 0)
        {
            try
            {
                using var process = Process.GetProcessById(snapshot.ForegroundPid);
                foregroundExe = process.ProcessName;
            }
            catch
            {
                // El proceso cambió de nombre o murió entre la lectura y la consulta.
            }
        }

        int? processCount = null;
        try
        {
            var all = Process.GetProcesses();
            processCount = all.Length;
            foreach (var process in all) process.Dispose();
        }
        catch
        {
            // Sin permiso para enumerar: queda null.
        }

        return (foregroundExe, processCount);
    }
}
