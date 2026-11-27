// The Quill vendor example in TypeScript. The host strips the types when it loads this file and checks none: the types are for your
// editor and `tsc`. Only syntax that is plain JavaScript once the types are gone is accepted (no `enum`, no `namespace` that holds values,
// no parameter properties, no decorators, no `export =`).
import { AgentVendor } from '../../../../bindings/js/canoa-sdk/src/vendor.js';

interface Mode<Id extends string = string> {
  id: Id;
  title: string;
}

interface Standard {
  id: string;
  title: string;
}

const MARK: string =
  "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'>" +
  "<path d='M3 3h18L3 21h18' fill='none' stroke='#2563EB' stroke-width='2'/></svg>";

function modes<T extends Mode>(...each: T[]): T[] {
  return each.map((one: T): T => ({ ...one }));
}

/** The vendor of an agent called Quill TS: the id its harness has, its name, the credential standards that are its own. */
export class QuillTs extends AgentVendor {
  static agent = 'quill-ts';
  static title = 'Quill TS';
  static program = 'Quill Agent';
  static vendor = 'quill-labs';
  static aos = 'quill-ts';
  static model_variable = 'QUILL_MODEL';
  static standards: Standard[] = [{ id: 'quill-key', title: 'Quill API key' }];
  static names = ['quill-agent'];
  static modes = modes<Mode<'ask' | 'code'>>(
    { id: 'ask', title: 'Ask' },
    { id: 'code', title: 'Code' },
  );
  static mark: string = MARK;
}
