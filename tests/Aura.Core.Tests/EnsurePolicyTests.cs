using Aura.Core.Health;

namespace Aura.Core.Tests;

public class EnsurePolicyTests
{
    private static readonly DateTimeOffset Now = new(2026, 12, 8, 9, 0, 0, TimeSpan.FromHours(-3));
    private static readonly TimeSpan Stale = TimeSpan.FromMinutes(10);

    [Fact]
    public void WithoutHeartbeat_Restarts()
    {
        var decision = EnsurePolicy.Decide(null, processAlive: true, Now, Stale);

        Assert.True(decision.Restart);
        Assert.Contains("sin latido", decision.Reason);
    }

    [Fact]
    public void WithoutProcess_Restarts()
    {
        var heartbeat = new HeartbeatState(Now.AddSeconds(-5), "reconcile", 10);
        var decision = EnsurePolicy.Decide(heartbeat, processAlive: false, Now, Stale);

        Assert.True(decision.Restart);
        Assert.Contains("proceso ausente", decision.Reason);
    }

    [Fact]
    public void RecentHeartbeat_DoesNotRestart()
    {
        var heartbeat = new HeartbeatState(Now.AddSeconds(-60), "reconcile", 10);
        var decision = EnsurePolicy.Decide(heartbeat, processAlive: true, Now, Stale);

        Assert.False(decision.Restart);
        Assert.Contains("latido reciente", decision.Reason);
    }

    [Fact]
    public void OldHeartbeat_RestartsEvenIfProcessExists()
    {
        var heartbeat = new HeartbeatState(Now.AddSeconds(-900), "reconcile", 10);
        var decision = EnsurePolicy.Decide(heartbeat, processAlive: true, Now, Stale);

        Assert.True(decision.Restart);
        Assert.Contains("latido viejo", decision.Reason);
    }

    [Fact]
    public void ResumeFromSleepWithClockJump_DoesNotRestart()
    {
        // El equipo durmió ocho horas: el reloj de pared salta, el contador monótono no.
        var heartbeat = new HeartbeatState(Now.AddHours(-8), "reconcile", 10, UptimeMs: 1_000_000);

        var decision = EnsurePolicy.Decide(heartbeat, processAlive: true, Now, Stale, tickNow: 1_030_000);

        Assert.False(decision.Restart);
        Assert.Contains("latido reciente", decision.Reason);
    }

    [Fact]
    public void MonotonicCounterFrozen_IsAStall()
    {
        var heartbeat = new HeartbeatState(Now.AddSeconds(-10), "reconcile", 10, UptimeMs: 1_000_000);

        var decision = EnsurePolicy.Decide(heartbeat, processAlive: true, Now, Stale, tickNow: 1_900_000);

        Assert.True(decision.Restart);
        Assert.Contains("latido viejo", decision.Reason);
    }
}
