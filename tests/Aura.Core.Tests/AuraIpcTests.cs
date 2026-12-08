using Aura.Core.Ipc;

namespace Aura.Core.Tests;

public class AuraIpcTests
{
    private static AuraStatus Sample() => new(
        "Ac", 80, 38000, 48000, null, "Auto", "Performance", "Calm",
        1.0, 0.2, 90, null, false, false, 1.0, 100, "chrome", 10);

    [Fact]
    public async Task Status_RoundTripsThroughPipe()
    {
        using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(10));
        var pipeName = "Aura.Test." + Guid.NewGuid().ToString("N");
        var server = new AuraIpcServer(request => new AuraReply(true, Status: Sample()), pipeName);
        var running = server.RunAsync(cts.Token);

        using var client = new AuraIpcClient(pipeName);
        Assert.True(await client.ConnectAsync(TimeSpan.FromSeconds(2), cts.Token));

        var reply = await client.RequestAsync(new AuraRequest("status"), cts.Token);

        Assert.NotNull(reply);
        Assert.True(reply!.Ok);
        Assert.Equal("Auto", reply.Status!.Mode);
        Assert.Equal(80, reply.Status.BatteryPercent);

        cts.Cancel();
        await running;
    }

    [Fact]
    public async Task UnknownCommand_IsRejectedWithoutHandler()
    {
        var called = false;
        using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(10));
        var pipeName = "Aura.Test." + Guid.NewGuid().ToString("N");
        var server = new AuraIpcServer(_ => { called = true; return new AuraReply(true); }, pipeName);
        var running = server.RunAsync(cts.Token);

        using var client = new AuraIpcClient(pipeName);
        Assert.True(await client.ConnectAsync(TimeSpan.FromSeconds(2), cts.Token));

        var reply = await client.RequestAsync(new AuraRequest("shutdown"), cts.Token);

        Assert.NotNull(reply);
        Assert.False(reply!.Ok);
        Assert.False(called);

        cts.Cancel();
        await running;
    }

    [Fact]
    public void InvalidJson_IsNull()
    {
        Assert.Null(AuraIpc.Deserialize<AuraRequest>("{no es json"));
        Assert.Null(AuraIpc.Deserialize<AuraRequest>(""));
    }

    [Fact]
    public void Status_ProjectsAutonomyFromCapacity()
    {
        var status = Sample() with { DischargeRateMw = 12000, RemainingMwh = 24000 };
        Assert.Equal(2.0, status.ProjectedHours);
        Assert.Equal(12.0, status.Watts);
    }

    [Fact]
    public void Status_WithoutRate_HasNoProjection()
    {
        var status = Sample() with { DischargeRateMw = null };
        Assert.Null(status.ProjectedHours);
        Assert.Null(status.Watts);
    }
}
