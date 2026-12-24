import 'package:caney/caney.dart' show AppWindows, AppWindowsScope;
import 'package:canoa/served/portal_session.dart';
import 'package:canoa/accounts/accounts_controller.dart';
import 'package:canoa/attention/notifications_host.dart';
import 'package:canoa/config/canoa_config.dart';
import 'package:canoa/l10n/app_text.dart' show AppTextHost;
import 'package:canoa/permissions/permission_rules.dart';
import 'package:canoa/profile/profile_home.dart';
import 'package:canoa/settings/advanced_config.dart';
import 'package:canoa/settings/network_routes.dart';
import 'package:canoa/settings/portal_instances.dart';
import 'package:canoa/settings/host_sections.dart';
import 'package:canoa/settings/provider_switches.dart';
import 'package:canoa/settings/notifications_section.dart' show NoticeLeave;
import 'package:canoa/settings/settings_page.dart';
import 'package:canoa/settings/history_settings.dart';
import 'package:canoa/settings/telemetry_settings.dart';
import 'package:canoa/shell/window_notices.dart';
import 'package:canoa/sources/sources.dart';
import 'package:canoa/store/catalog_sources.dart';
import 'package:canoa/store/content_settings.dart';
import 'package:canoa/store/programs.dart';
import 'package:canoa/theme/look.dart';
import 'package:canoa/voice/host_speech.dart';
import 'package:canoa/voice/outputs.dart';
import 'package:canoa/voice/pcm_player.dart' show PcmPlayer;
import 'package:canoa/voice/reply_reader.dart';
import 'package:canoa/voice/speech_backend.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';

import 'sample_render.dart';
import 'sections_fixture.dart';

/// Settings as a page on its own, with every configuration it applies kept: Settings has no Save, so what a test reads is
/// the last one applied.
final class SettingsHarness {
  final List<CanoaConfig> applied = [];

  /// What canoa.cfg would hold now.
  CanoaConfig get last => applied.last;
}

Future<SettingsHarness> openSettings(
  WidgetTester tester, {
  CanoaConfig config = const CanoaConfig(),
  String? section,
  Size size = const Size(1100, 1800),
  PermissionRules? rules,
  List<String> agents = const [],
  List<AgentSource> presets = const [],
  List<String> hosted = const [],
  Future<SourceCheck> Function(AgentSource source)? checkSource,
  ProgramStores? programs,
  Future<String?> Function(String template)? hostWorkspacePreview,
  Future<NoticeLeave> Function()? onAllowNotifications,
  ProfileHome? home,
  VoidCallback? onLoadout,
  ThemeData? theme,
  String version = '',
  AccountsController? accounts,
  List<SpeechBackend> voiceBackends = const [],
  HostSpeechCatalog? hostSpeech,
  VoiceOutputs? voiceOutputs,
  ReplyReader? reader,
  PcmPlayer? pcmPlayer,
  HostSections? hostSections,
  PortalSession? portal,
  ProviderSwitches? providers,
  TelemetrySettings? telemetry,
  HistorySettings? history,
  CatalogSources? catalogSources,
  ContentSettings? contentSettings,
  AdvancedConfig? advancedConfig,
  PortalInstances? portalAdmin,
  NotificationsController? notifications,
  NetworkRoutes? networkRoutes,
  String? language,
  AppWindows? windows,
}) async {
  await tester.binding.setSurfaceSize(size);
  addTearDown(() => tester.binding.setSurfaceSize(null));
  final harness = SettingsHarness();
  await tester.pumpWidget(MaterialApp(
    debugShowCheckedModeBanner: false,
    theme: theme ?? themeFor(LookId.canoa, sampleBrightness),
    builder: (context, child) => WindowNotices(child: child!),
    home: _inLanguage(language, _withWindows(windows, SettingsPage(
      config: config,
      apply: (changed) async {
        harness.applied.add(changed);
        return changed;
      },
      section: section,
      rules: rules,
      profileAgents: agents,
      presets: presets,
      hosted: hosted,
      checkSource: checkSource,
      programs: programs,
      hostWorkspacePreview: hostWorkspacePreview,
      onAllowNotifications: onAllowNotifications,
      home: home,
      onLoadout: onLoadout,
      version: version,
      accounts: accounts,
      voiceBackends: voiceBackends,
      hostSpeech: hostSpeech,
      voiceOutputs: voiceOutputs,
      reader: reader,
      pcmPlayer: pcmPlayer,
      hostSections: hostSections ?? builtInSections(),
      portal: portal,
      providers: providers,
      telemetry: telemetry,
      history: history,
      catalogSources: catalogSources,
      contentSettings: contentSettings,
      advancedConfig: advancedConfig,
      portalAdmin: portalAdmin,
      notifications: notifications,
      networkRoutes: networkRoutes,
    ))),
  ));
  await tester.pumpAndSettle();
  return harness;
}

/// [child] with [windows] given to the widgets below, when there are some.
Widget _withWindows(AppWindows? windows, Widget child) => windows == null ? child : AppWindowsScope(windows: windows, child: child);

/// [child] drawn in the app's words for [language] (a code), or as it is when none is given.
Widget _inLanguage(String? language, Widget child) => language == null ? child : AppTextHost(language: language, child: child);

/// Picks a section from the list at the left (or the list page at phone width).
Future<void> goTo(WidgetTester tester, String id) async {
  await tester.tap(find.byKey(Key('settings-nav-$id')));
  await tester.pumpAndSettle();
}

/// Picks [label] from the dropdown with [key].
Future<void> choose(WidgetTester tester, String key, String label) async {
  await tester.tap(find.byKey(Key(key)));
  await tester.pumpAndSettle();
  await tester.tap(find.text(label).last);
  await tester.pumpAndSettle();
}
