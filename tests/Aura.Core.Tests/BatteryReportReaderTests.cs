using Aura.Core.Power;

namespace Aura.Core.Tests;

public sealed class BatteryReportReaderTests
{
    private static readonly DateTime Start = new(2026, 12, 3, 21, 16, 43);

    private static UsagePhase Phase(string kind, DateTime start, TimeSpan duration, bool ac, int charge, int discharge) =>
        new(kind, start, duration, ac, charge, discharge, 48051);

    [Fact]
    public void LastSleepEpisode_PicksTheLongBlockAndIgnoresResumeNoise()
    {
        var phases = new List<UsagePhase>
        {
            Phase("Active", Start.AddHours(-2), TimeSpan.FromMinutes(30), true, 48051, 0),
            Phase("ConnectedStandby", Start, TimeSpan.FromMinutes(20), false, 48051, 1094),
            Phase("Suspend", Start.AddMinutes(20), TimeSpan.FromHours(20.5), false, 46957, 183),
            // Windows anota aquí el total de la ausencia en negativo; no debe restarse dos veces.
            Phase("ConnectedStandby", Start.AddHours(21), TimeSpan.FromSeconds(35), false, 46774, -1277),
            Phase("Suspend", Start.AddHours(21).AddSeconds(35), TimeSpan.FromSeconds(35), false, 46774, 0),
            Phase("ConnectedStandby", Start.AddHours(21).AddSeconds(70), TimeSpan.FromSeconds(35), false, 46774, 0),
            Phase("Active", Start.AddHours(21).AddMinutes(2), TimeSpan.FromMinutes(30), false, 46774, 0)
        };

        var episode = BatteryReportReader.LastSleepEpisode(phases);

        Assert.Equal(5, episode.Count);
        Assert.Equal(1277, episode.Where(phase => phase.DischargeMWh > 0).Sum(phase => phase.DischargeMWh));
        Assert.Equal(20.86, episode.Sum(phase => phase.Duration.TotalHours), 2);
    }

    [Fact]
    public void Parse_ReadsTheWindowsXmlShape()
    {
        const string xml = """
            <?xml version="1.0" encoding="utf-8"?>
            <BatteryReport xmlns="http://schemas.microsoft.com/battery/2012">
              <RecentUsage>
                <UsageEntry Timestamp="2026-12-04T00:16:43Z" LocalTimestamp="2026-12-03T21:16:43"
                            Duration="11996077984" Ac="0" EntryType="ConnectedStandby"
                            ChargeCapacity="48051" Discharge="1094" FullChargeCapacity="48051" IsNextOnBattery="0" />
                <UsageEntry Timestamp="2026-12-04T00:36:43Z" LocalTimestamp="2026-12-03T21:36:43"
                            Duration="738842991743" Ac="0" EntryType="Suspend"
                            ChargeCapacity="46957" Discharge="183" FullChargeCapacity="48051" IsNextOnBattery="1" />
              </RecentUsage>
            </BatteryReport>
            """;

        var phases = BatteryReportReader.Parse(xml);

        Assert.Equal(2, phases.Count);
        Assert.Equal("ConnectedStandby", phases[0].Kind);
        Assert.Equal(20, phases[0].Duration.TotalMinutes, 1);
        Assert.Equal(3.28, phases[0].Watts, 2);
        Assert.Equal(20.52, phases[1].Duration.TotalHours, 2);
        Assert.Equal(0.01, phases[1].Watts, 2);
        Assert.Equal(6.83, phases[0].PercentPerHour, 1);
    }
}