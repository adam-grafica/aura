using Aura.Core;
using Aura.Core.Health;
using Aura.Core.Tests.Fakes;

namespace Aura.Core.Tests;

public class HeartbeatTests
{
    private static string TempFile() =>
        Path.Combine(Path.GetTempPath(), "aura-hb-" + Guid.NewGuid().ToString("N"), "state.json");

    [Fact]
    public void Beat_WritesStateAndIncrementsIteration()
    {
        var clock = new FakeClock { Now = new DateTimeOffset(2026, 12, 7, 22, 0, 0, TimeSpan.FromHours(-3)) };
        var hb = new Heartbeat(TempFile(), clock);

        var first = hb.Beat("reconcile");
        var second = hb.Beat("reconcile");

        Assert.Equal(1, first.Iteration);
        Assert.Equal(2, second.Iteration);
        Assert.Equal("reconcile", hb.Read()!.Phase);
        Assert.Equal(clock.Now, hb.Read()!.At);
    }

    [Fact]
    public void Read_MissingOrCorrupt_ReturnsNull()
    {
        var dir = Path.Combine(Path.GetTempPath(), "aura-hb-" + Guid.NewGuid().ToString("N"));
        var path = Path.Combine(dir, "state.json");
        var hb = new Heartbeat(path, new SystemClock());
        Assert.Null(hb.Read());

        Directory.CreateDirectory(dir);
        File.WriteAllText(path, "{no es json");
        Assert.Null(hb.Read());

        File.WriteAllText(path, string.Empty);
        Assert.Null(hb.Read());
    }

    [Fact]
    public void Beat_WithoutWritePermission_DoesNotThrow()
    {
        // Una ruta imposible (un archivo usado como directorio) no puede tumbar al daemon.
        var blocker = Path.Combine(Path.GetTempPath(), "aura-hb-" + Guid.NewGuid().ToString("N"));
        File.WriteAllText(blocker, "bloqueo");
        var hb = new Heartbeat(Path.Combine(blocker, "state.json"), new FakeClock { Now = DateTimeOffset.Now });

        var state = hb.Beat("reconcile");

        Assert.Equal(1, state.Iteration);
        Assert.Null(hb.Read());
    }
}
