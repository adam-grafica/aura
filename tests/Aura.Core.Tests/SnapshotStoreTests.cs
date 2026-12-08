using Aura.Core.Persistence;

namespace Aura.Core.Tests;

public class SnapshotStoreTests
{
    private static string TempPath() =>
        Path.Combine(Path.GetTempPath(), "aura-snap-" + Guid.NewGuid().ToString("N"), "snapshot.json");

    [Fact]
    public async Task SaveThenLoad_RoundTrips()
    {
        var store = new JsonSnapshotStore(TempPath());
        var snapshot = new AuraSnapshot(
            Guid.NewGuid(), null, Guid.NewGuid(), 80, 90, 30, 60, 15,
            new DateTimeOffset(2026, 12, 8, 10, 0, 0, TimeSpan.FromHours(-3)));

        await store.SaveAsync(snapshot, CancellationToken.None);
        var loaded = await store.LoadAsync(CancellationToken.None);

        Assert.Equal(snapshot, loaded);
    }

    [Fact]
    public async Task Load_CorruptFile_ReturnsNullAndQuarantines()
    {
        var path = TempPath();
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        await File.WriteAllTextAsync(path, "{ no es json");
        var store = new JsonSnapshotStore(path);

        var loaded = await store.LoadAsync(CancellationToken.None);

        Assert.Null(loaded);
        Assert.False(File.Exists(path));
        Assert.Single(Directory.GetFiles(Path.GetDirectoryName(path)!, "snapshot.json.bad-*"));
    }
}
