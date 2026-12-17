// Extracted from Filee v2.6.0 (c85d7a8846fb), src/Filee.Engines/Magick/Apng.cs.
// Copyright (c) 2026 Myeonggu Kim (KnifeLemon) and Filee contributors. MIT; see ../LICENSE.
using System;

internal static class UpstreamDelta
{
    internal static (uint X, uint Y, uint Width, uint Height) Find(byte[] before, byte[] after, uint width, uint height)
    {
        var stride = (int)width * 4;
        int top = -1, bottom = -1, left = (int)width, right = -1;
        for (var y = 0; y < height; y++)
        {
            var rowBefore = before.AsSpan(y * stride, stride);
            var rowAfter = after.AsSpan(y * stride, stride);
            if (rowBefore.SequenceEqual(rowAfter))
                continue;
            if (top < 0)
                top = y;
            bottom = y;
            var first = rowBefore.CommonPrefixLength(rowAfter) / 4;
            var last = (int)width - 1;
            while (last > first && rowBefore.Slice(last * 4, 4).SequenceEqual(rowAfter.Slice(last * 4, 4)))
                last--;
            left = Math.Min(left, first);
            right = Math.Max(right, last);
        }
        if (top < 0)
            return (0, 0, 1, 1); // only the delay differs (another tick rate): repeat one pixel
        return ((uint)left, (uint)top, (uint)(right - left + 1), (uint)(bottom - top + 1));
    }

}
