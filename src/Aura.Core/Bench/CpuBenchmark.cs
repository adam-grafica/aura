using System.Diagnostics;
using System.Security.Cryptography;

namespace Aura.Core.Bench;

public static class CpuBenchmark
{
    public static double HashThroughputMbps(int megabytes = 96, int threads = 1)
    {
        var buffer = RandomNumberGenerator.GetBytes(Math.Max(1, megabytes) * 1024 * 1024);
        return HashThroughputMbps(buffer, threads);
    }

    public static double HashThroughputMbps(byte[] buffer, int threads)
    {
        threads = Math.Max(1, threads);
        var stopwatch = Stopwatch.StartNew();

        if (threads == 1)
        {
            using var sha = SHA256.Create();
            sha.ComputeHash(buffer);
        }
        else
        {
            var chunk = Math.Max(1, buffer.Length / threads);
            Parallel.For(0, threads, index =>
            {
                var offset = index * chunk;
                var length = Math.Min(chunk, buffer.Length - offset);
                if (length <= 0) return;
                using var sha = SHA256.Create();
                sha.ComputeHash(buffer, offset, length);
            });
        }

        stopwatch.Stop();
        var megabytesDone = buffer.Length / 1024.0 / 1024.0;
        return megabytesDone / Math.Max(stopwatch.Elapsed.TotalSeconds, 0.0001);
    }
}