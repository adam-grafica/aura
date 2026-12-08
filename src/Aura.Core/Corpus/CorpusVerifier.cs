using Aura.Core.Actuators;
using Aura.Core.Governance;

namespace Aura.Core.Corpus;

/// <summary>Primer desacierto encontrado, con la muestra exacta y los dos valores.</summary>
public sealed record CorpusMismatch(int Index, DateTimeOffset At, string Field, string Expected, string Actual);

/// <summary>Aciertos por campo a lo largo de todo el corpus.</summary>
public sealed record CorpusFieldResult(string Field, int Compared, int Mismatches);

/// <summary>Resultado de recalcular el corpus con los sensores grabados y el reloj grabado.</summary>
public sealed record CorpusVerification(
    string Path,
    int Version,
    int Samples,
    string ConfigHash,
    bool ConfigIntact,
    IReadOnlyList<CorpusFieldResult> Fields,
    int TotalMismatches,
    CorpusMismatch? FirstMismatch)
{
    public int FieldsCompared => Fields.Count;

    public bool Passed => TotalMismatches == 0;
}

/// <summary>
/// Recalcula las decisiones de un corpus sin tocar el sistema: misma configuración incrustada en la
/// cabecera, mismos sensores y el reloj grabado. Si el resultado coincide campo a campo con lo que
/// se grabó, la decisión demostró ser función pura de sensores + reloj, que es lo que una
/// reescritura (Rust) tiene que reproducir.
/// </summary>
public static class CorpusVerifier
{
    public static async Task<CorpusVerification> VerifyAsync(string path, CancellationToken ct = default)
    {
        var corpus = CorpusFormat.Load(path);
        var header = corpus.Header;
        var configIntact = CorpusFormat.ComputeConfigHash(header.Config) == header.ConfigHash;

        var actuator = new DryRunActuator();
        var source = new FixedSensorSource();
        var clock = new FixedClock();
        var governor = new Governor(header.Config, source, actuator, clock, new NullJournal(), NullEcoQosCoordinator.Instance);

        var compared = new Dictionary<string, int>(StringComparer.Ordinal);
        var mismatches = new Dictionary<string, int>(StringComparer.Ordinal);
        var total = 0;
        CorpusMismatch? first = null;

        foreach (var sample in corpus.Samples)
        {
            clock.Now = sample.At;
            source.Snapshot = sample.ToSnapshot();
            governor.Mode = sample.Input.Mode;

            var callsBefore = actuator.Calls.Count;
            await governor.TickAsync(ct).ConfigureAwait(false);
            var actual = CorpusDecision.From(
                governor.LastDecision,
                actuator.Calls.Skip(callsBefore).ToArray());

            var expectedFields = sample.Decision.Describe();
            var actualFields = actual.Describe();

            for (var field = 0; field < expectedFields.Count; field++)
            {
                var name = expectedFields[field].Field;
                compared[name] = compared.GetValueOrDefault(name) + 1;

                if (expectedFields[field].Value == actualFields[field].Value) continue;

                mismatches[name] = mismatches.GetValueOrDefault(name) + 1;
                total++;
                first ??= new CorpusMismatch(
                    sample.I,
                    sample.At,
                    name,
                    expectedFields[field].Value,
                    actualFields[field].Value);
            }
        }

        var fields = compared
            .Select(entry => new CorpusFieldResult(entry.Key, entry.Value, mismatches.GetValueOrDefault(entry.Key)))
            .ToArray();

        return new CorpusVerification(
            Path.GetFullPath(path),
            header.V,
            corpus.Samples.Count,
            header.ConfigHash,
            configIntact,
            fields,
            total,
            first);
    }
}
