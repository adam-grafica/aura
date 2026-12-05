using Aura.Core;
using Aura.Core.Persistence;

namespace Aura.Core.Tests;

public sealed class StandbyLedgerTests
{
    private static readonly DateTimeOffset Start = new(2026, 12, 3, 14, 0, 0, TimeSpan.Zero);

    [Fact]
    public void ShortGap_IsNotReportedAsResume()
        => Assert.False(StandbyLedger.ShouldReport(new StandbyDrain(TimeSpan.FromMinutes(2), 1, 30)));

    [Fact]
    public void LongGap_IsReportedAsResume()
        => Assert.True(StandbyLedger.ShouldReport(new StandbyDrain(TimeSpan.FromMinutes(30), 2, 4)));

    [Fact]
    public void NullDrain_IsNotReported()
        => Assert.False(StandbyLedger.ShouldReport(null));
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
    public async Task AppendDrain_KeepsHistoryAndReturnsTheNewest()
    {
        var directory = Path.Combine(Path.GetTempPath(), $"aura-standby-{Guid.NewGuid():N}");
        Directory.CreateDirectory(directory);
        try
        {
            var ledger = new StandbyLedger(Path.Combine(directory, "standby.json"));

            Assert.Null(await ledger.LoadLastDrainAsync(default));

            await ledger.AppendDrainAsync(new StandbyDrain(TimeSpan.FromMinutes(28), 4, 8.57), default);
            await ledger.AppendDrainAsync(new StandbyDrain(TimeSpan.FromMinutes(45), 3, 4.0), default);

            var last = await ledger.LoadLastDrainAsync(default);

            Assert.NotNull(last);
            Assert.Equal(45, last!.Asleep.TotalMinutes, 3);
            Assert.Equal(3, last.Percent);
            Assert.Equal(4.0, last.PercentPerHour, 3);
        }
        finally
        {
            if (Directory.Exists(directory)) Directory.Delete(directory, recursive: true);
        }
    }

    [Fact]
    public async Task LoadLastDrain_SkipsCorruptLines()
    {
        var directory = Path.Combine(Path.GetTempPath(), $"aura-standby-{Guid.NewGuid():N}");
        Directory.CreateDirectory(directory);
        try
        {
            var history = Path.Combine(directory, "standby-history.jsonl");
            await File.WriteAllTextAsync(
                history,
                "{\"At\":\"2026-12-03T20:00:00+00:00\",\"Asleep\":\"00:30:00\",\"Percent\":5,\"PercentPerHour\":10}" + Environment.NewLine +
                "{ linea partida" + Environment.NewLine);

            var last = await new StandbyLedger(Path.Combine(directory, "standby.json")).LoadLastDrainAsync(default);

            Assert.NotNull(last);
            Assert.Equal(5, last!.Percent);
        }
        finally
        {
            if (Directory.Exists(directory)) Directory.Delete(directory, recursive: true);
        }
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