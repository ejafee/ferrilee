using System;
using System.Buffers.Binary;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Runtime.Intrinsics;

// An algorithmically comparable managed control; this file is for benchmarking
// so we measure Rust against a fair alternative, not just the old loop.
internal static class ManagedDelta
{
    internal static (uint X, uint Y, uint Width, uint Height)
        Find(byte[] before, byte[] after, uint width, uint height)
    {
        var a = before.AsSpan();
        var b = after.AsSpan();
        var stride = checked((int)width * 4);
        var first = a.CommonPrefixLength(b);
        if (first == a.Length)
            return (0, 0, 1, 1);
        var last = first + LastDifference(a[first..], b[first..]);
        var top = first / stride;
        var bottom = last / stride;
        var firstX = first % stride / 4;
        var lastX = last % stride / 4;
        var left = Math.Min(firstX, lastX);
        var right = Math.Max(firstX, lastX);
        var maxX = (int)width - 1;
        for (var row = top; row <= bottom && (left > 0 || right < maxX); row++)
        {
            var at = row * stride;
            if (row != top && left > 0)
            {
                var n = left * 4;
                var offset = a.Slice(at, n).CommonPrefixLength(b.Slice(at, n));
                if (offset < n)
                    left = offset / 4;
            }
            if (row != bottom && right < maxX)
            {
                var from = at + (right + 1) * 4;
                var to = at + stride;
                var offset = LastDifference(a[from..to], b[from..to]);
                if (offset >= 0)
                    right += 1 + offset / 4;
            }
        }
        return ((uint)left, (uint)top, (uint)(right-left+1), (uint)(bottom-top+1));
    }

    private static int LastDifference(ReadOnlySpan<byte> a, ReadOnlySpan<byte> b)
    {
        var i = a.Length;
        if (Vector256.IsHardwareAccelerated)
        {
            ref var first = ref MemoryMarshal.GetReference(a);
            ref var second = ref MemoryMarshal.GetReference(b);
            while (i >= 32)
            {
                i -= 32;
                var equal = Vector256.Equals(Vector256.LoadUnsafe(ref first, (nuint)i),
                    Vector256.LoadUnsafe(ref second, (nuint)i)).ExtractMostSignificantBits();
                if (equal != uint.MaxValue)
                    return i + 31 - BitOperations.LeadingZeroCount(~equal);
            }
        }
        while (i >= 8)
        {
            i -= 8;
            var difference = BinaryPrimitives.ReadUInt64LittleEndian(a[i..])
                ^ BinaryPrimitives.ReadUInt64LittleEndian(b[i..]);
            if (difference != 0)
                return i + 7 - BitOperations.LeadingZeroCount(difference) / 8;
        }
        while (i > 0)
        {
            i--;
            if (a[i] != b[i])
                return i;
        }
        return -1;
    }
}
