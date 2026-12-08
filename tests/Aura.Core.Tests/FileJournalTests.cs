using Aura.Core.Logging;

namespace Aura.Core.Tests;

public class FileJournalTests
{
    private static string TempDirectory() =>
        Path.Combine(Path.GetTempPath(), "aura-log-" + Guid.NewGuid().ToString("N"));

    [Fact]
    public void Purge_DeletesOldLogsOnly()
    {
        var dir = TempDirectory();
        Directory.CreateDirectory(dir);
        var old = Path.Combine(dir, "aura-20260101.log");
        var recent = Path.Combine(dir, "aura-20261206.log");
        var foreign = Path.Combine(dir, "otra-cosa.log");
        File.WriteAllText(old, "x");
        File.WriteAllText(recent, "x");
        File.WriteAllText(foreign, "x");

        var deleted = new FileJournal(echo: false, directory: dir)
            .Purge(new DateTimeOffset(2026, 12, 7, 0, 0, 0, TimeSpan.Zero), keepDays: 30);

        Assert.Equal(1, deleted);
        Assert.False(File.Exists(old));
        Assert.True(File.Exists(recent));
        Assert.True(File.Exists(foreign));
    }

    [Fact]
    public void Write_CreatesDirectoryAndAppends()
    {
        var dir = TempDirectory();
        var journal = new FileJournal(echo: false, directory: dir);

        journal.Write("primera");
        journal.Write("segunda");

        var text = File.ReadAllText(Directory.GetFiles(dir, "aura-*.log").Single());
        Assert.Contains("primera", text);
        Assert.Contains("segunda", text);
    }

    [Fact]
    public void Write_OnUnwritableDirectory_DoesNotThrow()
    {
        var blocker = Path.Combine(Path.GetTempPath(), "aura-log-" + Guid.NewGuid().ToString("N"));
        File.WriteAllText(blocker, "bloqueo");

        new FileJournal(echo: false, directory: Path.Combine(blocker, "logs")).Write("no debe lanzar");
    }
}
