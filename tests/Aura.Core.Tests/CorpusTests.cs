using System.Text.Json;
using Aura.Core;
using Aura.Core.Corpus;
using Aura.Core.Governance;
using Aura.Core.Tests.Fakes;

namespace Aura.Core.Tests;

/// <summary>
/// Corpus de paridad: el formato tiene que sobrevivir ida y vuelta sin perder un decimal, y la
/// verificación tiene que demostrar que la decisión es función pura de sensores + reloj.
/// </summary>
public class CorpusTests
{
    private static readonly AuraConfig Config = new();

    private static string TempFile() =>
        Path.Combine(Path.GetTempPath(), $"aura-corpus-{Guid.NewGuid():N}.jsonl");

    private static CorpusRecorder Recorder(ISensorSource sensors, IClock clock, AuraConfig? config = null) =>
        new(config ?? Config, sensors, clock, "Aura", "0.0.1", new NullJournal());

    private static CorpusHeader Header(IClock clock, AuraConfig? config = null) =>
        CorpusHeader.Capture(config ?? Config, "Aura", "0.0.1", clock.Now, 1);

    /// <summary>Reloj que avanza un segundo por lectura: una lectura por muestra.</summary>
    private sealed class SteppingClock : IClock
    {
        private int _steps;

        public DateTimeOffset Start { get; } = new(2026, 12, 8, 9, 0, 0, TimeSpan.FromHours(1));

        public DateTimeOffset Now => Start.AddSeconds(_steps++);
    }

    /// <summary>Fuente guionizada: devuelve las muestras en orden y repite la última al agotarse.</summary>
    private sealed class ScriptedSensor : ISensorSource
    {
        private readonly Queue<SensorSnapshot> _queue;

        public ScriptedSensor(IEnumerable<SensorSnapshot> snapshots) => _queue = new(snapshots);

        public SensorSnapshot Last { get; private set; }

        public SensorSnapshot Read() => Last = _queue.Count > 0 ? _queue.Dequeue() : Last;
    }

    private sealed class BrokenSensor : ISensorSource
    {
        public SensorSnapshot Read() => throw new InvalidOperationException("sensor caído");
    }

    private static async Task<(CorpusCapture Capture, string Path)> CaptureAsync(
        ISensorSource sensors,
        IClock clock,
        int samples,
        AuraConfig? config = null)
    {
        var recorder = Recorder(sensors, clock, config);
        var capture = await recorder.CaptureAsync(
            Header(clock, config), samples, hz: 1, paced: false, sink: null, CancellationToken.None);

        var path = TempFile();
        CorpusFormat.Save(path, capture.Header, capture.Samples);
        return (capture, path);
    }

    private static string Serialize<T>(T value) => JsonSerializer.Serialize(value, CorpusFormat.Json);

    [Fact]
    public async Task Jsonl_RoundTripsHeaderAndSamplesWithoutLosingPrecision()
    {
        var clock = new SteppingClock();
        var sensor = new ScriptedSensor(new[]
        {
            FakeSensor.Make(ac: true, brightness: 90, foregroundCpu: 12.34, totalCpu: 22.22, queueLength: 4.5, dpcPercent: 3.25),
            FakeSensor.Make(ac: true, brightness: 90, foregroundCpu: 0, totalCpu: 3.5)
        });

        var (capture, path) = await CaptureAsync(sensor, clock, samples: 2);
        var loaded = CorpusFormat.Load(path);

        Assert.Equal(2, loaded.Samples.Count);
        Assert.Equal(Serialize(capture.Header), Serialize(loaded.Header));
        for (var i = 0; i < capture.Samples.Count; i++)
            Assert.Equal(Serialize(capture.Samples[i]), Serialize(loaded.Samples[i]));

        var lines = File.ReadAllLines(path);
        Assert.Equal(3, lines.Length);
        Assert.Contains("\"kind\":\"header\"", lines[0]);
        Assert.Contains("\"kind\":\"sample\"", lines[1]);
        Assert.DoesNotContain("\r", lines[1]);
    }

    [Fact]
    public async Task BatteryAndNoBatterySamples_MapToSnapshotsAndRoundTrip()
    {
        var clock = new SteppingClock();
        var sensor = new ScriptedSensor(new[]
        {
            FakeSensor.Make(ac: false, battery: 73, brightness: 55, idle: TimeSpan.FromSeconds(5)),
            FakeSensor.Make(ac: false, battery: -1, brightness: -1, idle: TimeSpan.FromSeconds(200))
        });

        var (capture, path) = await CaptureAsync(sensor, clock, samples: 2);

        Assert.Equal(73, capture.Samples[0].Sensors!.BatteryPercent);
        Assert.Equal(73, capture.Samples[0].ToSnapshot().BatteryPercent);
        Assert.Null(capture.Samples[1].Sensors!.BatteryPercent);
        Assert.Equal(-1, capture.Samples[1].ToSnapshot().BatteryPercent);
        Assert.Null(capture.Samples[1].Sensors!.BrightnessPercent);
        Assert.Equal(-1, capture.Samples[1].ToSnapshot().BrightnessPercent);
        Assert.Equal(PowerSource.Battery, capture.Samples[1].ToSnapshot().Source);

        // El Gobernador decide también sin batería: objetivo de brillo por inactividad.
        Assert.Equal(30, capture.Samples[1].Decision.BrightnessTarget);

        var loaded = CorpusFormat.Load(path);
        Assert.Equal(Serialize(capture.Samples[1]), Serialize(loaded.Samples[1]));

        var verification = await CorpusVerifier.VerifyAsync(path);
        Assert.True(verification.Passed);
        Assert.Equal(2, verification.Samples);
    }

    [Fact]
    public async Task BrokenSensor_RecordsNullAndKeepsSampling()
    {
        var clock = new SteppingClock();
        var (capture, path) = await CaptureAsync(new BrokenSensor(), clock, samples: 3);

        Assert.Equal(3, capture.Samples.Count);
        Assert.All(capture.Samples, sample =>
        {
            Assert.Null(sample.Sensors);
            Assert.NotNull(sample.Errors);
            Assert.Single(sample.Errors!);
            Assert.Contains("sensor caído", sample.Errors![0]);
            Assert.Equal(PowerSource.Battery, sample.ToSnapshot().Source);
            Assert.Equal(-1, sample.ToSnapshot().BatteryPercent);
        });

        // La partida sigue y la decisión grabada se puede recalcular con el mismo hueco.
        var verification = await CorpusVerifier.VerifyAsync(path);
        Assert.True(verification.Passed);
        Assert.Equal(3, verification.Samples);
    }

    [Fact]
    public async Task Verify_SyntheticThreeLineCorpus_ReportsZeroMismatches()
    {
        var clock = new SteppingClock();
        var sensor = new ScriptedSensor(new[]
        {
            FakeSensor.Make(ac: true, brightness: 90, foregroundCpu: 30, totalCpu: 40, queueLength: 5, dpcPercent: 6),
            FakeSensor.Make(ac: false, battery: 60, brightness: 55, foregroundCpu: 25, totalCpu: 35, queueLength: 9, dpcPercent: 14),
            FakeSensor.Make(ac: true, brightness: 90, temperature: 95)
        });

        var (_, path) = await CaptureAsync(sensor, clock, samples: 3);
        Assert.Equal(4, File.ReadAllLines(path).Length);

        var verification = await CorpusVerifier.VerifyAsync(path);

        Assert.Equal(3, verification.Samples);
        Assert.Equal(CorpusFormat.Version, verification.Version);
        Assert.Equal(14, verification.FieldsCompared);
        Assert.Equal(0, verification.TotalMismatches);
        Assert.Null(verification.FirstMismatch);
        Assert.True(verification.ConfigIntact);
        Assert.All(verification.Fields, field => Assert.Equal(field.Compared, field.Compared - field.Mismatches));
    }

    [Fact]
    public async Task Verify_DetectsASingleTamperedDecisionField()
    {
        var clock = new SteppingClock();
        var sensor = new ScriptedSensor(new[]
        {
            FakeSensor.Make(ac: true, brightness: 90),
            FakeSensor.Make(ac: false, battery: 60, brightness: 55, foregroundCpu: 40, totalCpu: 45),
            FakeSensor.Make(ac: true, brightness: 90)
        });

        var (capture, path) = await CaptureAsync(sensor, clock, samples: 3);

        var tampered = capture.Samples
            .Select((sample, index) => index == 1
                ? sample with { Decision = sample.Decision with { Profile = sample.Decision.Profile == PowerProfile.Eco ? PowerProfile.Performance : PowerProfile.Eco } }
                : sample)
            .ToArray();

        var tamperedPath = TempFile();
        CorpusFormat.Save(tamperedPath, capture.Header, tampered);

        var verification = await CorpusVerifier.VerifyAsync(tamperedPath);

        Assert.False(verification.Passed);
        Assert.Equal(1, verification.TotalMismatches);
        Assert.NotNull(verification.FirstMismatch);
        Assert.Equal(1, verification.FirstMismatch!.Index);
        Assert.Equal("profile", verification.FirstMismatch.Field);
        Assert.NotEqual(verification.FirstMismatch.Expected, verification.FirstMismatch.Actual);
        Assert.Equal(1, verification.Fields.Single(field => field.Field == "profile").Mismatches);
    }

    [Fact]
    public async Task ConfigWithProcessRules_RoundTripsAndKeepsHashIntact()
    {
        var config = new AuraConfig
        {
            AcBrightness = 85,
            ProcessRules = new[]
            {
                new ProcessRuleConfig { Pattern = "teams", Action = "eco" },
                new ProcessRuleConfig { Pattern = "audiodg", Action = "nunca" }
            }
        };

        var clock = new SteppingClock();
        var sensor = new ScriptedSensor(new[] { FakeSensor.Make(ac: true, brightness: 85) });
        var (capture, path) = await CaptureAsync(sensor, clock, samples: 1, config: config);

        var loaded = CorpusFormat.Load(path);

        Assert.Equal(2, loaded.Header.Config.ProcessRules!.Count);
        Assert.Equal("teams", loaded.Header.Config.ProcessRules![0].Pattern);
        Assert.Equal("nunca", loaded.Header.Config.ProcessRules![1].Action);
        Assert.Equal(CorpusFormat.ComputeConfigHash(config), capture.Header.ConfigHash);
        Assert.Equal(capture.Header.ConfigHash, loaded.Header.ConfigHash);

        var verification = await CorpusVerifier.VerifyAsync(path);
        Assert.True(verification.Passed);
        Assert.True(verification.ConfigIntact);
    }

    [Fact]
    public void UnsupportedVersion_IsRejected()
    {
        var path = TempFile();
        File.WriteAllText(path, "{\"v\":2,\"kind\":\"header\",\"config\":{}}\n");

        var error = Assert.Throws<InvalidDataException>(() => CorpusFormat.Load(path));
        Assert.Contains("versión", error.Message);
    }
}
