using Aura.Core.Health;
using Aura.Core.Tests.Fakes;

namespace Aura.Core.Tests;

public class StallWatchdogTests
{
    [Fact]
    public void Evaluate_OnlyAfterLimitWithoutPulse()
    {
        var clock = new FakeClock();
        var watchdog = new StallWatchdog(TimeSpan.FromSeconds(120), clock);
        watchdog.Pulse();

        clock.Advance(TimeSpan.FromSeconds(119));
        Assert.False(watchdog.Evaluate());

        clock.Advance(TimeSpan.FromSeconds(2));
        Assert.True(watchdog.Evaluate());

        watchdog.Pulse();
        Assert.False(watchdog.Evaluate());
    }

    [Fact]
    public void SinceLastPulse_TracksTheClock()
    {
        var clock = new FakeClock();
        var watchdog = new StallWatchdog(TimeSpan.FromSeconds(30), clock);
        clock.Advance(TimeSpan.FromSeconds(12));

        Assert.Equal(12, watchdog.SinceLastPulse.TotalSeconds, 3);
    }
}
