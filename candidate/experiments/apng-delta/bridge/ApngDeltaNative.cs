using System;
using System.IO;
using System.Runtime.InteropServices;

namespace Filee.Engines.Magick;

/// <summary>
/// Optional native APNG delta. Loading is delayed until the first eligible
/// conversion. Keep the library alongside the app; never search PATH or CWD.
/// </summary>
internal static unsafe class ApngDeltaNative
{
    [StructLayout(LayoutKind.Sequential)]
    internal struct Delta
    {
        internal uint X, Y, Width, Height, Changed;

        internal readonly (uint X, uint Y, uint Width, uint Height) Region => (X, Y, Width, Height);
    }

    // Prototype is opt-in. The real Filee route and data stay managed. A missing,
    // wrong-architecture or old library simply leaves the existing route intact.
    private static readonly Lazy<nint> Entry = new(Load);
    internal static bool IsAvailable => Entry.Value != 0;

    private static nint Load()
    {
        if (Environment.GetEnvironmentVariable("FERRILEE_APNG_DELTA") != "1")
            return 0;
        var file = OperatingSystem.IsWindows() ? "ferrilee_apng_delta.dll"
            : OperatingSystem.IsLinux() ? "libferrilee_apng_delta.so"
            : OperatingSystem.IsMacOS() ? "libferrilee_apng_delta.dylib" : null;
        if (file is null)
            return 0;

        nint handle = 0;
        try
        {
            if (!NativeLibrary.TryLoad(Path.Combine(AppContext.BaseDirectory, file), out handle))
                return 0;
            if (NativeLibrary.TryGetExport(handle, "ferrilee_apng_delta_v1", out var entry))
                return entry; // Keep loaded for process lifetime: callers share this entry.
            NativeLibrary.Free(handle);
        }
        catch (Exception e) when (e is DllNotFoundException or BadImageFormatException or FileLoadException)
        {
            if (handle != 0)
                NativeLibrary.Free(handle);
        }
        return 0;
    }

    internal static bool TryFind(byte[] before, byte[] after, uint width, uint height, out Delta delta)
    {
        delta = default;
        if (width == 0 || height == 0 || before.Length != after.Length
            || (ulong)width * height != (uint)before.Length / 4 || before.Length % 4 != 0)
            return false;
        var entry = Entry.Value;
        if (entry == 0)
            return false;
        var call = (delegate* unmanaged[Cdecl]<byte*, byte*, nuint, uint, uint, Delta*, int>)entry;
        // Borrow two pinned managed slices for this synchronous call. No marshalling
        // copies, allocations, callbacks or ownership transfers.
        Delta result;
        fixed (byte* previous = before, current = after)
        {
            if (call(previous, current, (nuint)before.Length, width, height, &result) != 0)
                return false;
        }
        if (result.Changed > 1 || result.Width == 0 || result.Height == 0
            || (ulong)result.X + result.Width > width || (ulong)result.Y + result.Height > height)
            return false;
        delta = result;
        return true;
    }
}
