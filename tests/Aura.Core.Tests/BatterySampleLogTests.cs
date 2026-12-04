using Aura.Core.Persistence;

namespace Aura.Core.Tests;

public sealed class BatterySampleLogTests
{
    [Fact]
    public async Task Append_KeepsOrderAndValues()
    {
        var directory = Path.Combine(Path.GetTempPath(), $"aura-battery-{Guid.NewGuid():N}");
        Directory.CreateDirectory(directory);
        try
        {
            var log = new BatterySampleLog(Path.Combine(directory, "battery-samples.jsonl"));
            var start = new DateTimeOffset(2026, 12, 3, 19, 0, 0, TimeSpan.FromHours(-3));

            await log.AppendAsync(new BatterySample(start, 98, 47100), default);
            await log.AppendAsync(new BatterySample(start.AddMinutes(1), 97, 46600), default);

            var samples = await log.LoadAsync(default);

            Assert.Equal(2, samples.Count);
            Assert.Equal(98, samples[0].Percent);
            Assert.Equal(46600, samples[1].RemainingMWh);
            Assert.Equal(start.AddMinutes(1), samples[1].At);
        }
        finally
        {
            if (Directory.Exists(directory)) Directory.Delete(directory, recursive: true);
        }
    }

    [Fact]
    public async Task Load_SkipsCorruptLinesAndMissingFile()
    {
        var directory = Path.Combine(Path.GetTempPath(), $"aura-battery-{Guid.NewGuid():N}");
        Directory.CreateDirectory(directory);
        try
        {
            var path = Path.Combine(directory, "battery-samples.jsonl");

            Assert.Empty(await new BatterySampleLog(path).LoadAsync(default));

            var good = @"{ ""At"": ""2026-12-03T22:00:00+00:00"", ""Percent"": 90, ""RemainingMWh"": 43000 }";
            await File.WriteAllTextAsync(
                path,
                good + Environment.NewLine + "{ linea cortada a mitad" + Environment.NewLine);

            var samples = await new BatterySampleLog(path).LoadAsync(default);

            Assert.Single(samples);
            Assert.Equal(90, samples[0].Percent);
        }
        finally
        {
            if (Directory.Exists(directory)) Directory.Delete(directory, recursive: true);
        }
    }
}