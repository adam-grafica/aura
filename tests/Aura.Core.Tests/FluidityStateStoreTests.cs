using Aura.Core.Persistence;

namespace Aura.Core.Tests;

public sealed class FluidityStateStoreTests
{
    [Fact]
    public async Task RoundTrip_PreservesUnknownSignalsAsNull()
    {
        var path = Path.Combine(Path.GetTempPath(), $"aura-fluidity-{Guid.NewGuid():N}.json");
        try
        {
            var store = new FluidityStateStore(path);
            var at = new DateTimeOffset(2026, 12, 5, 14, 30, 0, TimeSpan.Zero);

            await store.SaveAsync(new FluidityState(at, 3.25, null, "Elevated"), default);
            var loaded = await store.LoadAsync(default);

            Assert.NotNull(loaded);
            Assert.Equal(at, loaded!.At);
            Assert.Equal(3.25, loaded.QueueLength);
            Assert.Null(loaded.DpcPercent);
            Assert.Equal("Elevated", loaded.Level);
        }
        finally
        {
            if (File.Exists(path)) File.Delete(path);
        }
    }

    [Fact]
    public async Task MissingFile_ReturnsNull()
    {
        var store = new FluidityStateStore(Path.Combine(Path.GetTempPath(), $"aura-none-{Guid.NewGuid():N}.json"));
        Assert.Null(await store.LoadAsync(default));
    }
}