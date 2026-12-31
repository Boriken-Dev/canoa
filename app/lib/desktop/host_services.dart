import 'dart:async';

import 'package:flutter/widgets.dart' show BuildContext, VoidCallback;

import '../accounts/accounts_controller.dart';
import '../assistant/assistant.dart';
import '../chat/session_watch.dart' show SessionWatches;
import '../session_store.dart' show ChatSession;
import '../history/agent_switch.dart';
import '../ledger/running_sessions.dart';
import '../profile/profile_items.dart';
import '../providers/provider_catalog.dart';
import '../secrets/secrets_controller.dart';
import '../secrets/secrets_host.dart';
import '../served/host_files.dart' show HostFiles;
import '../settings/advanced_config.dart';
import '../settings/portal_instances.dart';
import '../settings/network_routes.dart';
import '../usage/limit_rules.dart';
import '../settings/extension_settings.dart';
import '../settings/provider_switches.dart';
import '../store/catalog_sources.dart';
import '../store/content_settings.dart';
import '../settings/host_sections.dart';
import '../settings/schedules_settings.dart';
import '../settings/shell_settings.dart';
import '../files/viewers/extension_viewers.dart' show ExtensionViewers;
import '../settings/history_settings.dart';
import '../settings/telemetry_settings.dart';
import '../setup/setup_controller.dart';
import '../shell/hosts/environments.dart';
import '../shell/panel_tabs.dart';
import '../store/programs.dart';
import '../store/store_jobs.dart';
import '../store/store_extensions.dart';
import '../surfaces/terminal_host.dart' show ControlTerminals;
import '../theme/vendor_looks.dart';
import '../usage/usage_model.dart';
import '../voice/host_speech.dart';
import '../voice/host_speech_output.dart';
import '../voice/record_capture.dart';
import '../workspace/host_folders.dart';
import 'control_client.dart' show ControlFailed, hostWords;
import 'host_control.dart';
import 'host_grants.dart';

/// Groups the control-channel clients, controllers and caches that reach the host this app talks to, keeping widget state for UI.
final class HostServices {
  HostServices({
    required this.control,
    HostFiles? hostFilesOverride,
    HostFolders? hostFoldersOverride,
    AudioCapture? speechCapture,
    AgentMoves? agentMovesOverride,
    this._accountsController,
    String Function()? language,
    VoidCallback? onGrantsChanged,
    VoidCallback? onFoldersChanged,
    VoidCallback? onProgramsChanged,
    VoidCallback? onExtensionsChanged,
    Future<void> Function()? afterProgramChange,
    Future<bool> Function()? onRestartForExtensions,
    Future<void> Function()? onExtensionsSaved,
    Future<void> Function(BuildContext, String)? onAfterExtensionInstall,
    Future<ChatSession> Function(AssistantOpened)? attachAssistant,
    void Function(ChatSession)? widenAssistant,
    bool Function(ChatSession)? assistantOpen,
  }) : hostFiles = hostFilesOverride ?? (control == null ? null : HostFiles(control)),
       hostFolders = hostFoldersOverride ?? (control == null ? null : HostFolders(control)) {
    final c = control;
    if (language != null) c?.language ??= language;
    grants = c == null ? null : (HostGrants(() => c.ready(wait: false))..addListener(onGrantsChanged ?? () {}));
    running = c == null
        ? null
        : RunningSessions(() async {
            final answer = await (await c.ready(wait: false)).call('sessions/running');
            if (answer is! Map || answer['sessions'] is! List) return const [];
            return [for (final each in answer['sessions'] as List) ?RunningSession.parse(each)];
          });
    assistant = c == null || attachAssistant == null || widenAssistant == null
        ? null
        : AssistantController(
            (method, params) async => (await c.ready(wait: false)).call(method, params),
            attach: attachAssistant,
            widen: widenAssistant,
            isOpen: assistantOpen ?? (_) => true,
            reconnected: c.reconnected,
          );
    jobsHeld = StoreJobs(control: c == null ? null : () => c.ready(wait: false));
    programsHeld = c == null
        ? null
        : (ProgramStores(control: () => c.ready(wait: false), open: c.open, afterChange: afterProgramChange, jobs: jobsHeld)
            ..addListener(onProgramsChanged ?? () {}));
    extensionsHeld = c == null
        ? null
        : (StoreExtensions(
            control: () => c.ready(wait: false),
            open: c.open,
            jobs: jobsHeld,
            mayInstall: () => grants?.may(HostGrants.hosting) ?? false,
            restart: onRestartForExtensions,
            saved: onExtensionsSaved,
            afterInstall: onAfterExtensionInstall,
          )..addListener(onExtensionsChanged ?? () {}));
    hostSpeech = c == null
        ? null
        : HostSpeechCatalog(
            c,
            capture: speechCapture ?? const RecordCapture(),
            grants: grants,
            programs: ProgramStores(control: () => c.ready(wait: false), open: c.open, kind: 'programs', jobs: jobsHeld),
          );
    hostVoices = hostSpeech == null ? null : HostVoiceCatalog(hostSpeech!.call);
    terminals = c == null ? null : ControlTerminals(c);
    panelTabs = c == null ? null : PanelTabKinds((method, params) async => (await c.ready(wait: false)).call(method, params));
    fileViewers = c == null ? null : ExtensionViewers((method, params) async => (await c.ready(wait: false)).call(method, params));
    hostSections = c == null
        ? HostSections.withoutHost()
        : HostSections(
            (method, params) async => (await c.ready(wait: false)).call(method, params),
            language: language,
            // A call that waits on a server (a sign-in test) has a link of its own, so nothing else the app asks of the host waits behind it.
            slow: (method, params) async {
              final client = await c.open(wait: false);
              try {
                return await client.call(method, params, null, const Duration(minutes: 2));
              } finally {
                unawaited(client.close());
              }
            },
          );
    secretsHeld = c == null ? null : SecretsController(host: ControlSecretsHost(c));
    moves = agentMovesOverride ?? (c == null ? null : ControlAgentMoves(() => c.ready()));
    portable = moves == null ? null : PortableAgents(moves!);
    extensionSettingsHeld = hostFiles == null
        ? null
        : ExtensionSettings(
            files: hostFiles!,
            types: () async {
              final held = extensionsHeld;
              if (held == null) return const {};
              await held.refresh();
              return held.addedBy;
            },
            restart: onRestartForExtensions,
            saved: onExtensionsSaved,
          );
    providerSwitchesHeld = c == null ? null : ProviderSwitches((method, params) async => (await c.ready(wait: false)).call(method, params), restart: onRestartForExtensions);
    schedulesHeld = c == null ? null : ScheduledTasks((method, params) async => (await c.ready(wait: false)).call(method, params));
    setupHeld = c == null ? null : SetupController((method, params) async => (await c.ready(wait: false)).call(method, params));
    telemetryHeld = c == null ? null : TelemetrySettings((method, params) async => (await c.ready(wait: false)).call(method, params), restart: onRestartForExtensions);
    historyHeld = c == null ? null : HistorySettings((method, params) async => (await c.ready(wait: false)).call(method, params), restart: onRestartForExtensions);
    catalogSourcesHeld = c == null ? null : CatalogSources((method, params) async => (await c.ready(wait: false)).call(method, params));
    contentSettingsHeld = c == null ? null : ContentSettings((method, params) async => (await c.ready(wait: false)).call(method, params));
    advancedConfigHeld = c == null ? null : AdvancedConfig((method, params) async => (await c.ready(wait: false)).call(method, params));
    portalAdminHeld = c == null ? null : PortalInstances((method, params) async => (await c.ready(wait: false)).call(method, params));
    networkRoutesHeld = c == null ? null : NetworkRoutes((method, params) async => (await c.ready(wait: false)).call(method, params));
    environmentsHeld = c == null ? null : HostEnvironments((method, params) async => (await c.ready(wait: false)).call(method, params, null, const Duration(seconds: 60)));
    limitsHeld = c == null ? null : LimitsController((method, params) async => (await c.ready(wait: false)).call(method, params), advancedConfigHeld!);
    shellSettingsHeld = hostFiles == null
        ? null
        : ShellSettings(files: hostFiles!, restart: onRestartForExtensions, saved: onExtensionsSaved);
    if (hostFolders != null && onFoldersChanged != null) hostFolders!.addListener(onFoldersChanged);
  }

  final HostControl? control;
  final AccountsController? Function()? _accountsController;
  late final HostGrants? grants;
  late final RunningSessions? running;

  /// The host's assistant, when this app is connected to a host that can be asked.
  late final AssistantController? assistant;

  /// The watches of the host's shared sessions.
  late final SessionWatches? watches = control == null
      ? null
      : SessionWatches((method, params) async => (await control!.ready(wait: false)).call(method, params), reconnected: control!.reconnected);
  late final HostSpeechCatalog? hostSpeech;
  late final HostVoiceCatalog? hostVoices;
  final HostFiles? hostFiles;
  final HostFolders? hostFolders;
  late final ControlTerminals? terminals;
  late final PanelTabKinds? panelTabs;

  /// The viewers the host's extensions offer the Files surface.
  late final ExtensionViewers? fileViewers;
  late final HostSections hostSections;
  late final UsageController? usageHeld = control == null
      ? null
      : UsageController(sources: [ControlUsageSource(UsageController.localHost, control!)], accounts: _accountsController?.call());
  late final SecretsController? secretsHeld;
  late final AgentMoves? moves;
  late final PortableAgents? portable;
  late final ProgramStores? programsHeld;

  /// The host's installs, updates and removals, queued and followed from any client; the tasks area shows them.
  late final StoreJobs? jobsHeld;
  late final StoreExtensions? extensionsHeld;
  late final ExtensionSettings? extensionSettingsHeld;
  late final ShellSettings? shellSettingsHeld;
  late final ProviderSwitches? providerSwitchesHeld;
  late final ScheduledTasks? schedulesHeld;
  late final TelemetrySettings? telemetryHeld;

  /// What the host needs set up before something can start: the first-start screen, the banner and the Setup needed page read it.
  late final SetupController? setupHeld;

  /// Where sessions are kept, set up in Settings where this key may change the host's own settings.
  late final HistorySettings? historyHeld;
  late final CatalogSources? catalogSourcesHeld;
  late final ContentSettings? contentSettingsHeld;
  late final AdvancedConfig? advancedConfigHeld;

  /// The people's hosts a portal runs and its controller's settings, for the administrator of the portal this host reads.
  late final PortalInstances? portalAdminHeld;
  late final NetworkRoutes? networkRoutesHeld;

  /// The places agents work, which the host lists: this computer and the environments its canoa.cfg names.
  late final HostEnvironments? environmentsHeld;
  late final LimitsController? limitsHeld;

  bool may(String grant) => grants?.may(grant) ?? false;

  /// Asks the host for the look families it lists.
  Future<void> loadLooks() async {
    final c = control;
    if (c == null) return;
    try {
      final client = await c.ready(wait: false);
      vendorLooks.adopt(await client.call('looks/list', const {}));
    } on Object catch (error) {
      vendorLooks.failed(error is ControlFailed || error is StateError ? hostWords(error) : 'no link');
    }
  }

  /// Reads again what the host offers from its libraries (agents, looks, settings sections, panel tabs, file viewers, profile items)
  /// after it added or removed an extension without starting again.
  Future<void> reloadOffers() async {
    await Future.wait([loadProviders(), loadLooks(), loadProfileItems()]);
  }

  /// Asks the host which agents it has loaded.
  Future<void> loadProviders() async {
    final c = control;
    if (c == null) return;
    try {
      final client = await c.ready(wait: false);
      providerCatalog.adopt(await client.call('providers/list', const {}));
    } on Object catch (error) {
      providerCatalog.failed(error is ControlFailed || error is StateError ? hostWords(error) : 'no link');
    }
  }

  /// Asks the host which items a profile may set.
  Future<void> loadProfileItems({bool wait = false}) async {
    final c = control;
    if (c == null) return;
    try {
      final client = await c.ready(wait: wait);
      unawaited(hostSections.load());
      unawaited(panelTabs?.load());
      unawaited(fileViewers?.load());
      profileItems.adopt(await client.call('profile_items/list', const {}));
      if (profileItems.asksForClientCertificate) {
        try {
          profileCertificates.adopt(await client.call('network/client_certificates', const {}));
        } on Object {
          profileCertificates.failed();
        }
      }
      if (profileItems.asksForNetworkRoute) {
        try {
          profileRoutes.adopt(await client.call('routes/list', const {}));
        } on Object {
          profileRoutes.failed();
        }
      }
    } on Object catch (error) {
      profileItems.failed(error is ControlFailed || error is StateError ? hostWords(error) : 'no link');
    }
  }

  void dispose() {
    running?.dispose();
    assistant?.dispose();
    jobsHeld?.dispose();
    hostFolders?.dispose();
    unawaited(control?.close());
  }
}
