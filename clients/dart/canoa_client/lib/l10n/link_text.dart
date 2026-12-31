/// What a program says when `link` ends, in English and Spanish. `{program}` is the command that was started.
const Map<String, String> linkEnglish = {
  'link.ended': 'The link ended.',
  'link.host_ended': 'The host ended the link.',
  'link.config': 'The configuration could not be read.',
  'link.held': 'Another program holds the home and takes no link.',
  'link.program_ended': 'The link program ended ({code}).',
  'link.not_started': 'Could not start {program}.',
  'link.refused': 'The host refused this link.',
  'link.revoked': 'The host revoked this link.',
  'link.stopping': 'The host is stopping.',
  'link.lost': 'The link to the host was lost.',
  'link.protocol': "The link's frames could not be read.",
  'link.closed': 'The link has ended.',
};

/// The same sentences in Spanish.
const Map<String, String> linkSpanish = {
  'link.ended': 'El enlace terminó.',
  'link.host_ended': 'El host terminó el enlace.',
  'link.config': 'No se pudo leer la configuración.',
  'link.held': 'Otro programa tiene el directorio y no admite un enlace.',
  'link.program_ended': 'El programa del enlace terminó ({code}).',
  'link.not_started': 'No se pudo iniciar {program}.',
  'link.refused': 'El host rechazó este enlace.',
  'link.revoked': 'El host revocó este enlace.',
  'link.stopping': 'El host se está deteniendo.',
  'link.lost': 'Se perdió el enlace con el host.',
  'link.protocol': 'No se pudieron leer las tramas del enlace.',
  'link.closed': 'El enlace terminó.',
};
