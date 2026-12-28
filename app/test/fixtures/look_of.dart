import 'package:canoa/theme/look.dart';
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' show ChatDensity, ChatLook;
import 'package:material_ui/material_ui.dart';

/// The id of the look [theme] was made of, at whatever detail, told by its conversation look, which a theme read from a context
/// keeps as the same object.
String lookOf(ThemeData theme) => [for (final density in ChatDensity.values) ...appLooks(density)]
    .firstWhere((look) => identical(look.theme(theme.brightness).extension<ChatLook>(), theme.extension<ChatLook>()))
    .id;
