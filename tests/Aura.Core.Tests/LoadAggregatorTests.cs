using Aura.Core.Sensors;

namespace Aura.Core.Tests;

public sealed class LoadAggregatorTests
{
    [Fact]
    public void Aggregate_AveragesByNameAndOrdersByCpu()
    {
        var sample1 = new List<ProcessLoad>
        {
            new("chrome", 10, 1024, 100),
            new("zed", 2, 0, 300)
        };
        var sample2 = new List<ProcessLoad>
        {
            new("chrome", 20, 2048, 200),
            new("zed", 4, 0, 400)
        };

        var result = LoadAggregator.Aggregate(new[] { sample1, sample2 });

        Assert.Equal(2, result.Count);
        Assert.Equal("chrome", result[0].Name);
        Assert.Equal(15, result[0].CpuPercent, 3);
        Assert.Equal(1536, result[0].IoBytesPerSec, 3);
        Assert.Equal(200, result[0].WorkingSetBytes);
        Assert.Equal("zed", result[1].Name);
        Assert.Equal(3, result[1].CpuPercent, 3);
        Assert.Equal(400, result[1].WorkingSetBytes);
    }

    [Fact]
    public void Aggregate_FoldsDuplicateNamesCaseInsensitively()
    {
        var sample = new List<ProcessLoad>
        {
            new("Chrome", 5, 0, 100),
            new("chrome", 7, 0, 100)
        };

        var result = LoadAggregator.Aggregate(new[] { sample });

        Assert.Single(result);
        Assert.Equal(6, result[0].CpuPercent, 3);
    }

    [Fact]
    public void Aggregate_IgnoresEmptySamples()
    {
        var sample = new List<ProcessLoad> { new("aura", 1.5, 0, 50) };

        var result = LoadAggregator.Aggregate(new[] { new List<ProcessLoad>(), sample, new List<ProcessLoad>() });

        Assert.Single(result);
        Assert.Equal("aura", result[0].Name);
    }

    [Fact]
    public void Aggregate_ReturnsEmptyWhenThereIsNothing()
    {
        Assert.Empty(LoadAggregator.Aggregate(Array.Empty<IReadOnlyList<ProcessLoad>>()));
    }
}