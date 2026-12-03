using Aura.Core;
using Aura.Core.Persistence;

namespace Aura.Core.Tests;

public sealed class StandbyLedgerTests
{
    private static readonly DateTimeOffset Start = new(2026, 12, 3, 14, 0, 0, TimeSpan.Zero);

    [Fact]
    public void ComputeDrain_ReportsPercentPerHour()
    {
        var before = new StandbyRecord(Start, PowerSource.Battery, 80, 38000);
        var after = new StandbyRecord(Start.AddMinutes(60), PowerSource.Battery, 77, 36500);

        var drain = StandbyLedger.ComputeDrain(before, after);

        Assert.NotNull(drain);
        Assert.Equal(TimeSpan.FromMinutes(60), drain!.Asleep);
        Assert.Equal(3, drain.Percent);
        Assert.Equal(3.0, drain.PercentPerHour, 3);
    }

    [Fact]
    public void ComputeDrain_IgnoresShortGaps()
    {
        var before = new StandbyRecord(Start, PowerSource.Battery, 80, 38000);
        var after = new StandbyRecord(Start.AddMinutes(1), PowerSource.Battery, 80, 38000);

        Assert.Null(StandbyLedger.ComputeDrain(before, after));
    }

    [Fact]
    public void ComputeDrain_IgnoresGapsWithPowerConnected()
    {
        var before = new StandbyRecord(Start, PowerSource.Battery, 80, 38000);
        var after = new StandbyRecord(Start.AddMinutes(60), PowerSource.Ac, 100, 48000);

        Assert.Null(StandbyLedger.ComputeDrain(before, after));
    }

    [Fact]
    public void ComputeDrain_HandlesUnknownPercent()
    {
        var before = new StandbyRecord(Start, PowerSource.Battery, -1, 38000);
        var after = new StandbyRecord(Start.AddMinutes(30), PowerSource.Battery, 76, 36000);

        Assert.Null(StandbyLedger.ComputeDrain(before, after));
    }

    [Fact]
    public async Task SaveAndLoad_RoundTrips()
    {
        var path = Path.Combine(Path.GetTempPath(), $"aura-standby-{Guid.NewGuid():N}.json");
        try
        {
            var ledger = new StandbyLedger(path);
            var record = new StandbyRecord(Start, PowerSource.Battery, 64, 30000);

            await ledger.SaveAsync(record, default);
            var loaded = await ledger.LoadAsync(default);

            Assert.Equal(record, loaded);
        }
        finally
        {
            if (File.Exists(path)) File.Delete(path);
        }
    }
}