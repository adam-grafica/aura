namespace Aura.Core;

public static class StoragePaths
{
    public static string DataDirectory => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData), "Aura");

    public static string LogDirectory => Path.Combine(DataDirectory, "logs");

    public static string BenchDirectory => Path.Combine(DataDirectory, "bench");

    public static string EnsureDirectory(string path)
    {
        Directory.CreateDirectory(path);
        return path;
    }
}