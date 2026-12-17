using System.Buffers.Binary;
using System.Diagnostics;
using System.Security.Cryptography;
using Filee.Engines.Archives;
using Filee.Engines.Magick;
using ImageMagick;
using ImageMagick.Formats;

internal static class Program
{
    private const int StandardTicks = 100;
    private static readonly CancellationToken None = CancellationToken.None;

    public static int Main(string[] args)
    {
        var scratch = Directory.CreateTempSubdirectory("ferrilee-apng-").FullName;
        try
        {
            if (args is ["--fixture", var fixture])
            {
                using var gif = new MagickImageCollection();
                gif.Add(Solid(MagickColors.Red, 256, 128, 4));
                gif.Add(Solid(MagickColors.Red, 256, 128, 8));
                gif.Add(Solid(MagickColors.Blue, 256, 128, 12));
                gif.Add(Solid(MagickColors.Green, 256, 128, 17));
                gif.Write(fixture, MagickFormat.Gif);
                return 0;
            }
            if (args is ["--measure", var method, var path])
            {
                Measure(method, path);
                return 0;
            }
            Parity(scratch);
            return 0;
        }
        finally
        {
            Directory.Delete(scratch, true);
        }
    }

    private static MagickImage Solid(IMagickColor<byte> color, uint width, uint height, uint delay, int ticks = StandardTicks)
        => new(color, width, height) { AnimationDelay = delay, AnimationTicksPerSecond = ticks, AnimationIterations = 3 };

    private static MagickImage Raw(uint w, uint h, byte[] bytes)
    {
        var image = new MagickImage();
        image.ReadPixels(bytes, new PixelReadSettings(w, h, StorageType.Char, PixelMapping.RGBA));
        image.AnimationDelay = 20;
        image.AnimationTicksPerSecond = StandardTicks;
        image.AnimationIterations = 3;
        return image;
    }

    private static void Parity(string folder)
    {
        using var red = Solid(MagickColors.Red, 64, 48, 10);
        using var same = Solid(MagickColors.Red, 64, 48, 15);
        using var sameSlow = Solid(MagickColors.Red, 64, 48, 50, 250);
        using var small = Solid(new MagickColor(0, 0, 255, 60), 40, 30, 20);
        using var big = Solid(MagickColors.Green, 128, 98, 27);
        using var box = (MagickImage)red.Clone();
        box.AnimationDelay = 21;
        using (var pixels = box.GetPixels())
            pixels.SetArea(10, 20, 4, 3, Enumerable.Repeat(new byte[] { 0, 0, 255 }, 12).SelectMany(p => p).ToArray());
        var exif = new ExifProfile();
        exif.SetValue(ExifTag.Software, "Ferrilee APNG audit");
        red.SetProfile(exif);

        Check("single", [red], 1);
        Check("duplicates", [red, same, same], 1);
        Check("ticks", [red, same, sameSlow, box], 3);
        Check("variables", [big, small, small, red], 3);
        Check("crops", [red, box, same, same], 3);
        Check("placeholders", [sameSlow, same, sameSlow, red], 4);

        // High entropy + two distinct 800×576 frames exercises IDAT/fdAT
        // segmentation, the 1 MiB maximum and sequence numbering.
        var rng = new Random(204);
        var random = new byte[800 * 576 * 4];
        rng.NextBytes(random);
        using var noise1 = Raw(800, 576, random);
        rng.NextBytes(random);
        using var noise2 = Raw(800, 576, random);
        Check("chunks", [noise1, noise2], 2);

        var unused = Path.Combine(folder, "cancelled.apng");
        using (var cancellation = new CancellationTokenSource())
        {
            cancellation.Cancel();
            VerifyCancellation(() => ApngRolling.Write([red,box,same], unused, cancellation.Token));
            Require(!File.Exists(unused), "early cancellation wrote output");
        }
        var existing = Path.Combine(folder, "sentinel.apng");
        byte[] marker = [9, 8, 7];
        File.WriteAllBytes(existing, marker);
        using (var cancellation = new CancellationTokenSource())
        {
            var frames = new CancelDuringWrite([red,box,same,sameSlow,small], cancellation);
            VerifyCancellation(() => ApngRolling.Write(frames, existing, cancellation.Token));
            Require(File.ReadAllBytes(existing).SequenceEqual(marker), "late cancellation replaced an existing output");
        }
        Console.WriteLine($"PASS: actual Filee APNG parity with .NET Magick 15.0.0; native accelerated={ApngDeltaNative.IsAvailable}");

        void Check(string title, IMagickImage<byte>[] frames, int expectedCount)
        {
            var original = Path.Combine(folder, title + "-baseline.apng");
            var revised = Path.Combine(folder, title + "-candidate.apng");
            ApngOriginal.Write(frames, original, None);
            ApngRolling.Write(frames, revised, None);
            var expected = File.ReadAllBytes(original);
            var actual = File.ReadAllBytes(revised);
            var chunks = ValidateChunks(actual, expectedCount, frames[0].AnimationIterations);
            var expectedWithoutClock = MaskWallClock(expected);
            var actualWithoutClock = MaskWallClock(actual);
            Require(expectedWithoutClock.SequenceEqual(actualWithoutClock),
                $"{title}: emitted PNG bytes differ at offset {expectedWithoutClock.AsSpan().CommonPrefixLength(actualWithoutClock)}, lengths {expected.Length}/{actual.Length}");
            using var a = ApngOriginal.Read(original);
            using var b = ApngOriginal.Read(revised);
            Require(a.Count == expectedCount && b.Count == a.Count, $"bad decoded frame count for {title}");
            for (var i = 0; i < a.Count; i++)
                Require(a[i].Compare(b[i], ErrorMetric.Absolute) == 0 && a[i].AnimationDelay == b[i].AnimationDelay,
                    $"pixel/timing changed for {title} frame {i}");
            if (title == "chunks")
                Require(chunks > 1, "large fixture did not split fdAT data");
            Console.WriteLine($"PASS: {title}, {expectedCount} frame(s), bytes + CRC + sequence + decoded pixels/delays");
        }
    }

    private static byte[] MaskWallClock(byte[] bytes)
    {
        // Magick.NET keeps the tIME chunk even with PNG date text excluded.
        // Do not turn process scheduling across a UTC second into a parity failure.
        var masked = (byte[])bytes.Clone();
        var at = 8;
        while (at < bytes.Length)
        {
            var span = masked.AsSpan(at);
            var length = checked((int)BinaryPrimitives.ReadUInt32BigEndian(span));
            if (span.Slice(4, 4).SequenceEqual("tIME"u8))
            {
                Require(length == 7, "unexpected timestamp chunk");
                span.Slice(8, length + 4).Clear();
            }
            at += length + 12;
        }
        return masked;
    }

    private static int ValidateChunks(byte[] bytes, int expectedCount, uint plays)
    {
        int at = 8, control = -1, imageData = -1, frameCount = 0, dataChunks = 0;
        uint sequence = 0;
        while (at < bytes.Length)
        {
            var span = bytes.AsSpan(at);
            var length = checked((int)BinaryPrimitives.ReadUInt32BigEndian(span));
            var data = span.Slice(8, length);
            var checksum = BinaryPrimitives.ReadUInt32BigEndian(span[(8 + length)..]);
            Require(Crc32.Compute(span.Slice(4, length + 4)) == checksum, "chunk CRC differs");
            var type = span.Slice(4, 4);
            if (type.SequenceEqual("acTL"u8))
            {
                Require(control == -1 && BinaryPrimitives.ReadUInt32BigEndian(data) == expectedCount
                    && BinaryPrimitives.ReadUInt32BigEndian(data[4..]) == plays, "invalid patched frame count/plays");
                control = at;
            }
            if (type.SequenceEqual("fcTL"u8))
            {
                Require(BinaryPrimitives.ReadUInt32BigEndian(data) == sequence++, "wrong control sequence");
                Require(data[24] == 0 && data[25] == 0, "original writer's source/none semantics changed");
                frameCount++;
            }
            if (type.SequenceEqual("IDAT"u8) && imageData == -1)
                imageData = at;
            if (type.SequenceEqual("fdAT"u8))
            {
                Require(data.Length <= 1_048_580 && BinaryPrimitives.ReadUInt32BigEndian(data) == sequence++,
                    "wrong fdAT sequence or chunk size");
                dataChunks++;
            }
            at += length + 12;
            if (type.SequenceEqual("IEND"u8))
                break;
        }
        Require(at == bytes.Length && control >= 8 && control < imageData && frameCount == expectedCount, "invalid chunk timeline");
        return dataChunks;
    }

    private static void VerifyCancellation(Action write)
    {
        try { write(); }
        catch (OperationCanceledException) { return; }
        throw new InvalidOperationException("Expected cancellation.");
    }

    private static void Require(bool test, string reason)
    {
        if (!test)
            throw new InvalidOperationException(reason);
    }

    private static void Measure(string variant, string target)
    {
        using var process = Process.GetCurrentProcess();
        using var collection = new MagickImageCollection();
        // Moving colored patch on a static canvas: representative of a mostly
        // static UI animation. Distinct original frames are retained in both cases.
        var w = (uint)(int.TryParse(Environment.GetEnvironmentVariable("FERRILEE_TEST_WIDTH"), out var width) ? width : 1280);
        var h = (uint)(int.TryParse(Environment.GetEnvironmentVariable("FERRILEE_TEST_HEIGHT"), out var height) ? height : 720);
        var n = int.TryParse(Environment.GetEnvironmentVariable("FERRILEE_TEST_FRAMES"), out var count) ? count : 64;
        var patch = Enumerable.Repeat(new byte[] { 11, 181, 209 }, 18 * 26).SelectMany(p => p).ToArray();
        for (var i = 0; i < n; i++)
        {
            var image = Solid(MagickColors.LightGray, w, h, 3);
            using (var pixels = image.GetPixels())
                pixels.SetArea(24 + 4 * i, 102 + i % 9, 18, 26, patch);
            collection.Add(image);
        }
        GC.Collect();
        GC.WaitForPendingFinalizers();
        var input = collection.ToList();
        using (var warm = Solid(MagickColors.LightGray, 2, 2, 1))
            Write([warm]);
        process.Refresh();
        var initial = process.WorkingSet64;
        var startCpu = process.TotalProcessorTime;
        var startAlloc = GC.GetTotalAllocatedBytes(precise: true);
        var stopwatch = Stopwatch.StartNew();
        Write(input);
        var elapsedMs = stopwatch.Elapsed.TotalMilliseconds;
        var allocated = GC.GetTotalAllocatedBytes(precise: true) - startAlloc;
        process.Refresh();
        var cpuMs = (process.TotalProcessorTime - startCpu).TotalMilliseconds;
        var peak = process.PeakWorkingSet64;
        using var output = File.OpenRead(target);
        var bytes = output.Length;
        var sha256 = Convert.ToHexString(SHA256.HashData(output));
        Console.WriteLine($"{variant},{w}x{h},{n},{initial / 1048576.0:F1},{peak / 1048576.0:F1},{elapsedMs:F1},{cpuMs:F1},{allocated / 1048576.0:F1},{bytes},{sha256},native={ApngDeltaNative.IsAvailable}");

        void Write(IReadOnlyList<IMagickImage<byte>> frames)
        {
            if (variant == "baseline")
                ApngOriginal.Write(frames, target, None);
            else if (variant is "rolling" or "native")
                ApngRolling.Write(frames, target, None);
            else
                throw new ArgumentException("Unsupported measurement mode: " + variant);
        }
    }

    private sealed class CancelDuringWrite(IMagickImage<byte>[] frames, CancellationTokenSource cancellation)
        : IReadOnlyList<IMagickImage<byte>>
    {
        private int reads;
        public int Count => frames.Length;
        public IMagickImage<byte> this[int index] => frames[index];
        public IEnumerator<IMagickImage<byte>> GetEnumerator()
        {
            var pass = ++reads;
            for (var i = 0; i < frames.Length; i++)
            {
                if (pass >= 4 && i == 3)
                    cancellation.Cancel();
                yield return frames[i];
            }
        }
        System.Collections.IEnumerator System.Collections.IEnumerable.GetEnumerator() => GetEnumerator();
    }
}
