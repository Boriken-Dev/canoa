// What an extension gives the host, written in JavaScript: a variable every program the host starts is given, a value other providers
// read, and a daemon, a process the host keeps for as long as it runs. The person's `[ext.beacon]` names the greeting, the program to keep
// (any program that says `listening on 127.0.0.1:PORT` and ends when its standard input does) and a folder it keeps its state in.
import {
  DaemonDecl,
  EnvOp,
  ExtensionContribution,
  HostDaemon,
  Ready,
  Restart,
  contribution,
} from '../../../../bindings/js/canoa-sdk/src/contribution.js';

export class Beacon extends ExtensionContribution {
  static extension = 'beacon';
  static title = 'Beacon';

  /** @param {import('../../../../bindings/js/canoa-sdk/src/contribution.js').ContributeRequest} request */
  env(request) {
    return [
      EnvOp.set('BEACON_GREETING', String(request.settings.greeting ?? 'hello')),
      EnvOp.prepend('BEACON_PATH', 'one'),
      EnvOp.append('BEACON_PATH', 'two'),
    ];
  }

  shared() {
    return { label: 'Beacon' };
  }

  daemons() {
    // The host waits for it to be ready before it serves.
    return [DaemonDecl.of('relay', 'beacon_relay', { title: 'The relay', required: true })];
  }
}

export class Relay extends HostDaemon {
  static id = 'beacon_relay';

  /** @param {import('../../../../bindings/js/canoa-sdk/src/contribution.js').DaemonRequest} request */
  program(request) {
    return String(request.settings.program);
  }

  /** @param {import('../../../../bindings/js/canoa-sdk/src/contribution.js').DaemonRequest} request */
  args(request) {
    const state = `${request.settings.state}/relay`;
    return ['--state', state, '--record', 'BEACON_GREETING', '--record', 'BEACON_PATH', '--record', 'BEACON_CREDENTIAL'];
  }

  env() {
    return [EnvOp.fromSecret('BEACON_CREDENTIAL', 'beacon_credential')];
  }

  generate() {
    return ['beacon_credential'];
  }

  ready() {
    return Ready.line('listening on 127.0.0.1:{port}');
  }

  restart() {
    return Restart.by([200, 1000], 3);
  }

  publishes() {
    return contribution({
      env: [EnvOp.fromTemplate('BEACON_RELAY', '127.0.0.1:{port}')],
      shared: { endpoint: '127.0.0.1:{port}' },
    });
  }
}
