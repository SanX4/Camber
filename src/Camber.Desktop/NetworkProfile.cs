using System;
using System.Collections.Generic;
using System.Linq;
using System.Net;
using System.Net.NetworkInformation;
using System.Net.Sockets;
using System.Runtime.InteropServices;

namespace Camber.Desktop;

internal enum NetworkProfileKind { Unknown, Public, Private, Domain }

/// <summary>
/// Reads the Windows network profile (Public / Private / Domain) for an adapter address. Camber's
/// firewall rules apply to Private networks only, so a Public profile makes the phone time out.
/// Read-only; it never changes a Windows setting. Any failure reports Unknown so no false warning is shown.
/// </summary>
internal static class NetworkProfile
{
    public static NetworkProfileKind ForAddress(string address)
    {
        try
        {
            if (!IPAddress.TryParse(address, out var ip)) return NetworkProfileKind.Unknown;
            var adapter = NetworkInterface.GetAllNetworkInterfaces().FirstOrDefault(n => n.GetIPProperties().UnicastAddresses.Any(a => a.Address.Equals(ip)));
            if (adapter is null || !Guid.TryParse(adapter.Id, out var adapterId)) return NetworkProfileKind.Unknown;
            return ForAdapter(adapterId);
        }
        catch (Exception e) when (e is COMException or InvalidCastException or ArgumentException or NetworkInformationException) { return NetworkProfileKind.Unknown; }
    }

    internal static NetworkProfileKind ForAdapter(Guid adapterId)
    {
        var manager = (INetworkListManager)new NetworkListManagerClass();
        var connections = manager.GetNetworkConnections();
        while (connections.Next(1, out var connection, out var fetched) == 0 && fetched == 1)
        {
            if (connection.GetAdapterId() != adapterId) continue;
            return connection.GetNetwork().GetCategory() switch
            {
                NetworkCategory.Public => NetworkProfileKind.Public,
                NetworkCategory.Private => NetworkProfileKind.Private,
                NetworkCategory.DomainAuthenticated => NetworkProfileKind.Domain,
                _ => NetworkProfileKind.Unknown,
            };
        }
        return NetworkProfileKind.Unknown;
    }

    private enum NetworkCategory { Public = 0, Private = 1, DomainAuthenticated = 2 }

    [ComImport, Guid("DCB00C01-570F-4A9B-8D69-199FDBA5723B")] private class NetworkListManagerClass { }

    // Vtable order follows netlistmgr.idl. Unused slots are declared only to keep the layout exact.
    [ComImport, Guid("DCB00000-570F-4A9B-8D69-199FDBA5723B"), InterfaceType(ComInterfaceType.InterfaceIsDual)]
    private interface INetworkListManager
    {
        [return: MarshalAs(UnmanagedType.Interface)] object GetNetworks(int flags);
        [return: MarshalAs(UnmanagedType.Interface)] object GetNetwork(Guid networkId);
        [return: MarshalAs(UnmanagedType.Interface)] IEnumNetworkConnections GetNetworkConnections();
    }

    [ComImport, Guid("DCB00006-570F-4A9B-8D69-199FDBA5723B"), InterfaceType(ComInterfaceType.InterfaceIsDual)]
    private interface IEnumNetworkConnections
    {
        [return: MarshalAs(UnmanagedType.Interface)] object get__NewEnum();
        [PreserveSig] int Next(uint count, [MarshalAs(UnmanagedType.Interface)] out INetworkConnection connection, out uint fetched);
    }

    [ComImport, Guid("DCB00005-570F-4A9B-8D69-199FDBA5723B"), InterfaceType(ComInterfaceType.InterfaceIsDual)]
    private interface INetworkConnection
    {
        [return: MarshalAs(UnmanagedType.Interface)] INetwork GetNetwork();
        bool get_IsConnectedToInternet();
        bool get_IsConnected();
        int GetConnectivity();
        Guid GetConnectionId();
        Guid GetAdapterId();
    }

    [ComImport, Guid("DCB00002-570F-4A9B-8D69-199FDBA5723B"), InterfaceType(ComInterfaceType.InterfaceIsDual)]
    private interface INetwork
    {
        [return: MarshalAs(UnmanagedType.BStr)] string GetName();
        void SetName([MarshalAs(UnmanagedType.BStr)] string name);
        [return: MarshalAs(UnmanagedType.BStr)] string GetDescription();
        void SetDescription([MarshalAs(UnmanagedType.BStr)] string description);
        Guid GetNetworkId();
        int GetDomainType();
        [return: MarshalAs(UnmanagedType.Interface)] object GetNetworkConnections();
        void GetTimeCreatedAndConnected(out uint a, out uint b, out uint c, out uint d);
        bool get_IsConnectedToInternet();
        bool get_IsConnected();
        int GetConnectivity();
        NetworkCategory GetCategory();
    }
}
