using System.Diagnostics;
using System.Security.Cryptography;

namespace Aura.Core.Bench;

public sealed record DiskBenchResult(double WriteMbps, double ReadMbps);

public static class DiskBenchmark
{
    public const long DefaultSizeBytes = 256L * 1024 * 1024;
    public const long MinimumFreeBytes = 5L * 1024 * 1024 * 1024;

    public static DiskBenchResult? Run(string directory, long sizeBytes = DefaultSizeBytes)
    {
        var drive = new DriveInfo(Path.GetPathRoot(Path.GetFullPath(directory)) ?? "C:\\");
        if (drive.AvailableFreeSpace < MinimumFreeBytes) return null;

        Directory.CreateDirectory(directory);
        var path = Path.Combine(directory, $"aura-bench-{Guid.NewGuid():N}.bin");
        var buffer = RandomNumberGenerator.GetBytes(4 * 1024 * 1024);

        try
        {
            var write = Stopwatch.StartNew();
            using (var stream = new FileStream(path, FileMode.CreateNew, FileAccess.Write, FileShare.None, 1024 * 1024, FileOptions.SequentialScan))
            {
                long written = 0;
                while (written < sizeBytes)
                {
                    var length = (int)Math.Min(buffer.Length, sizeBytes - written);
                    stream.Write(buffer, 0, length);
                    written += length;
                }

                stream.Flush(flushToDisk: true);
            }

            write.Stop();

            var read = Stopwatch.StartNew();
            using (var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.None, 1024 * 1024, FileOptions.SequentialScan))
            {
                var sink = new byte[1024 * 1024];
                while (stream.Read(sink, 0, sink.Length) > 0)
                {
                }
            }

            read.Stop();

            var megabytes = sizeBytes / 1024.0 / 1024.0;
            return new DiskBenchResult(
                megabytes / Math.Max(write.Elapsed.TotalSeconds, 0.0001),
                megabytes / Math.Max(read.Elapsed.TotalSeconds, 0.0001));
        }
        finally
        {
            try
            {
                if (File.Exists(path)) File.Delete(path);
            }
            catch
            {
                // Archivo temporal en uso: se deja para limpieza manual.
            }
        }
    }
}