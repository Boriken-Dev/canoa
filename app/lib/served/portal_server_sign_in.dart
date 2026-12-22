import 'package:caney/window_files.dart' show openLinkWhen;
import 'package:material_ui/material_ui.dart';

import '../acp/served_host.dart';
import '../auth/peer_proof.dart';
import '../l10n/app_text.dart';
import 'portal_link.dart';
import 'portal_sign_in_page.dart';

/// What signing in to a server came to: the portal's address, and the person's host as it lists itself once signed in.
final class ServerSignedIn {
  const ServerSignedIn({required this.address, required this.host, this.introduce});

  /// The portal's own address.
  final Uri address;

  /// Has the portal introduce this app's key, which [localPeer] names under a method, to [host]; throws [PortalPairingFailed] or
  /// [PortalSignedOut] when it cannot. Null where no portal link kept the sign-in.
  final Future<void> Function(Future<String> Function(PeerMethod method) localPeer)? introduce;

  /// The host the portal started for the person; its `peer` and `method` are its claim, which the proof at connect checks.
  final ServedHost host;
}

/// Why signing in to a server ended without a host to add: the person left, or the address did not answer as a portal does.
final class ServerSignInFailed implements Exception {
  const ServerSignInFailed(this.message);
  final String message;
  @override
  String toString() => message;
}

/// Signs in to the portal at [address] on a screen of its own, over the app's HTTP client with a cookie jar, and answers the person's
/// host. The link that signed in is kept (`PortalLinks`) for what looks at the connection afterwards. Null when the person leaves the
/// screen without signing in; [ServerSignInFailed] when the portal gave no host after a sign-in.
typedef ServerSignIn = Future<ServerSignedIn?> Function(BuildContext context, Uri address);

/// [ServerSignIn] with the portal's own sign-in (`PortalSignInPage`, which draws caney's screen).
Future<ServerSignedIn?> signInToServer(BuildContext context, Uri address) async {
  final base = PortalLink.baseOf(address.toString());
  if (base == null) throw ServerSignInFailed(context.t('portal_signin.server_bad_address'));
  final notAPortal = context.t('portal_signin.server_not_a_portal');
  final link = PortalLink.at(base);
  final signedIn = await Navigator.of(context).push<bool>(
    MaterialPageRoute<bool>(
      fullscreenDialog: true,
      builder: (page) => Scaffold(
        appBar: AppBar(title: Text(page.t('portal_signin.server_heading'))),
        body: PortalSignInPage(
          client: link.signIn,
          onSignedIn: () => Navigator.of(page).pop(true),
          // An Office dialog's handoff is the web app's: nothing here asks for one.
          onHandoff: (_) => Navigator.of(page).pop(true),
          // The handoff is asked for after the click, so the tab is asked for in it and sent there once it is known.
          openPage: (address) => openLinkWhen(page, systemBrowserAddress(link, address)),
        ),
      ),
    ),
  );
  if (signedIn != true) {
    link.close();
    return null;
  }
  final host = await link.host();
  if (host == null) {
    link.close();
    throw ServerSignInFailed(notAPortal);
  }
  PortalLinks.keep(link);
  return ServerSignedIn(
    address: base,
    host: host,
    introduce: (localPeer) => link.introduce(host, localPeer: localPeer),
  );
}

/// The address [page], one of the portal's own pages, opens at in the system's browser. That browser holds none of the app's cookies,
/// so a sign-in that waits for a code goes on there by the string the portal gives for it (`PortalSignInClient.handoff`); a portal that
/// gives none gets the address as it is, where the person signs in again.
Future<Uri> systemBrowserAddress(PortalLink link, Uri page) async {
  try {
    return await link.signIn.handoff() ?? page;
  } on Object {
    return page;
  }
}
