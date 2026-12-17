using Filee.Engines.Magick;
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.Linq;
using System.Runtime.InteropServices;

using Rect = (uint X, uint Y, uint Width, uint Height);
using Compute = System.Func<byte[], byte[], uint, uint, (uint X, uint Y, uint Width, uint Height)>;

internal static class Program
{
    private static ulong sink;

    private static Rect Native(byte[] before, byte[] after, uint width, uint height)
    {
        if (!ApngDeltaNative.TryFind(before, after, width, height, out var result))
            throw new InvalidOperationException("No native result");
        return result.Region;
    }

    private static Rect Bridged(byte[] before, byte[] after, uint width, uint height)
        => ApngDeltaNative.TryFind(before, after, width, height, out var result)
            ? result.Region : UpstreamDelta.Find(before, after, width, height);

    public static int Main(string[] args)
    {
        CultureInfo.CurrentCulture = CultureInfo.InvariantCulture;
        var noNative = args.Contains("--fallback");
        if (ApngDeltaNative.IsAvailable == noNative)
            throw new InvalidOperationException(noNative ? "Expected no native library" : "Native library not loaded");
        Parity(noNative);
        if (noNative || args.Contains("--parity-only"))
            return 0;

        Console.WriteLine($"Runtime: {RuntimeInformation.FrameworkDescription}; {RuntimeInformation.OSDescription}; " +
            $"arch {RuntimeInformation.ProcessArchitecture}; AVX2 {System.Runtime.Intrinsics.X86.Avx2.IsSupported}");
        Console.WriteLine("dimensions,pattern,bytes per frame,upstream_us,managed_us,rust_pinvoke_us,rust_vs_upstream,rust_vs_managed");
        foreach (var (width, height) in new[] { (64,64), (480,270), (1920,1080), (3840,2160) })
        foreach (var pattern in new[] { "identical", "center_patch", "sparse_edges", "horizontal_band", "full" })
        {
            var (a, b) = Frames(width, height, pattern);
            Measure(width, height, a, b, pattern);
        }
        Console.WriteLine($"workload checksum={sink}");
        return 0;
    }

    private static void Parity(bool noNative)
    {
        var rng = new Random(424242);
        for (var n = 0; n < 6_000; n++)
        {
            uint width = (uint)rng.Next(1, 99), height = (uint)rng.Next(1, 46);
            var a = new byte[width * height * 4];
            rng.NextBytes(a);
            var b = (byte[])a.Clone();
            for (var i = n % 19; i > 0; i--)
                b[rng.Next(b.Length)] ^= (byte)rng.Next(1, 256);
            var expected = UpstreamDelta.Find(a, b, width, height);
            if (ManagedDelta.Find(a, b, width, height) != expected || Bridged(a, b, width, height) != expected)
                throw new InvalidOperationException($"Parity mismatch on {width}x{height}, case {n}");
            var accepted = ApngDeltaNative.TryFind(a, b, width, height, out var delta);
            if (accepted == noNative || accepted && (delta.Changed != 0) == a.AsSpan().SequenceEqual(b))
                throw new InvalidOperationException($"Bad identical flag or availability, case {n}");
        }
        if (ApngDeltaNative.TryFind(new byte[1], new byte[1], 0, 1, out _)
            || ApngDeltaNative.TryFind(new byte[15], new byte[15], 2, 2, out _)
            || ApngDeltaNative.TryFind(new byte[16], new byte[15], 2, 2, out _))
            throw new InvalidOperationException("Invalid native request was accepted");
        Console.WriteLine($"PASS: 6,000 deterministic C# ↔ Rust parity cases + invalid inputs ({(noNative ? "managed fallback" : "native bridge")}).");
    }

    private static (byte[], byte[]) Frames(int width, int height, string pattern)
    {
        var rng = new Random(9010 + width * 100 + height);
        var a = new byte[width * height * 4];
        rng.NextBytes(a);
        var b = (byte[])a.Clone();
        switch (pattern)
        {
            case "identical": break;
            case "center_patch":
                for (var y = height / 2; y < height / 2 + Math.Min(82, height / 4); y++)
                    for (var x = width / 2; x < width / 2 + Math.Min(82, width / 4); x++)
                        b[(y * width + x) * 4] ^= 0x11;
                break;
            case "sparse_edges":
                b[(height / 16 * width + width - 1) * 4 + 3] ^= 0xff;
                b[((height - height / 16 - 1) * width) * 4] ^= 0xff;
                break;
            case "horizontal_band":
                for (var y = height / 5; y < height / 4; y++)
                    for (var x = width / 10; x < width - width / 10; x++)
                        b[(y * width + x) * 4 + 2] ^= 0x70;
                break;
            case "full":
                rng.NextBytes(b);
                break;
            default: throw new ArgumentException(pattern);
        }
        return (a, b);
    }

    private static void Measure(int wi, int he, byte[] a, byte[] b, string pattern)
    {
        var w = checked((uint)wi); var h = checked((uint)he);
        Compute[] variants = [UpstreamDelta.Find, ManagedDelta.Find, Native];
        var desired = variants[0](a, b, w, h);
        var limit = new int[variants.Length];
        var measurements = variants.Select(_ => new List<double>()).ToList();
        for (var i = 0; i < variants.Length; i++)
        {
            if (variants[i](a, b, w, h) != desired)
                throw new InvalidOperationException("Benchmark parity mismatch: " + pattern);
            var n = 1;
            while (n < 1 << 22 && Time(variants[i], a, b, w, h, n) < 25_000)
                n *= 2;
            limit[i] = n;
        }
        // Interleave variants across rounds to reduce frequency/heat bias.
        for (var round = 0; round < 7; round++)
            for (var slot = 0; slot < variants.Length; slot++)
            {
                var i = (round + slot) % variants.Length;
                measurements[i].Add(Time(variants[i], a, b, w, h, limit[i]) / limit[i]);
            }
        var v = measurements.Select(values => values.Order().ElementAt(values.Count / 2)).ToArray();
        Console.WriteLine($"{wi}x{he},{pattern},{a.Length},{v[0]:F3},{v[1]:F3},{v[2]:F3},{v[0]/v[2]:F2},{v[1]/v[2]:F2}");
    }

    private static double Time(Compute compute, byte[] a, byte[] b, uint w, uint h, int count)
    {
        var start = Stopwatch.GetTimestamp();
        ulong sum = 0;
        for (var i = 0; i < count; i++)
        {
            var r = compute(a, b, w, h);
            sum += r.X + r.Y + r.Width + r.Height;
        }
        var elapsed = Stopwatch.GetElapsedTime(start).TotalMicroseconds;
        sink ^= sum;
        return elapsed;
    }
}
