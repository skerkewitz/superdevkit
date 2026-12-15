/**
 * The code editor: CodeMirror 6 with highlighting for the kit's files (C, the assembler's, JSON, TOML,
 * Markdown), line numbers, undo and search. Nothing more on purpose: no completion, no diagnostics.
 */
import { useEffect, useRef } from 'react';
import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands';
import { cpp } from '@codemirror/lang-cpp';
import { json } from '@codemirror/lang-json';
import { markdown } from '@codemirror/lang-markdown';
import { HighlightStyle, StreamLanguage, bracketMatching, indentOnInput, syntaxHighlighting } from '@codemirror/language';
import { gas } from '@codemirror/legacy-modes/mode/gas';
import { toml } from '@codemirror/legacy-modes/mode/toml';
import { highlightSelectionMatches, searchKeymap } from '@codemirror/search';
import { EditorState, type Extension } from '@codemirror/state';
import {
  EditorView, drawSelection, highlightActiveLine, highlightActiveLineGutter, keymap, lineNumbers,
} from '@codemirror/view';
import { tags } from '@lezer/highlight';
import type { Language } from './paths';

function languageSupport(language: Language): Extension {
  switch (language) {
    case 'c': return cpp();
    case 'asm': return StreamLanguage.define(gas);
    case 'json': return json();
    case 'toml': return StreamLanguage.define(toml);
    case 'markdown': return markdown();
    case 'plain': return [];
  }
}

/** The colours of the code, from the studio's palette (studio.css). */
const highlight = HighlightStyle.define([
  { tag: [tags.keyword, tags.controlKeyword, tags.modifier], color: 'var(--primary)' },
  { tag: [tags.typeName, tags.standard(tags.typeName)], color: 'var(--secondary)' },
  { tag: [tags.string, tags.special(tags.string), tags.character], color: 'var(--success-bright)' },
  { tag: [tags.number, tags.bool, tags.null], color: 'var(--warning)' },
  { tag: [tags.comment, tags.lineComment, tags.blockComment], color: 'var(--text-muted)', fontStyle: 'italic' },
  { tag: [tags.processingInstruction, tags.meta], color: 'var(--danger-text)' },
  { tag: [tags.function(tags.variableName), tags.labelName], color: 'var(--secondary)' },
  { tag: [tags.heading], color: 'var(--primary)', fontWeight: 'bold' },
  { tag: [tags.propertyName], color: 'var(--secondary)' },
]);

const theme = EditorView.theme({
  '&': { height: '100%', backgroundColor: 'var(--inset)', color: 'var(--text)' },
  '.cm-scroller': { fontFamily: 'var(--mono)', fontSize: '13px', lineHeight: '1.5' },
  '.cm-content': { caretColor: 'var(--primary)' },
  '.cm-cursor': { borderLeftColor: 'var(--primary)' },
  '.cm-gutters': { backgroundColor: 'var(--sunken)', color: 'var(--text-faint)', border: 'none' },
  '.cm-activeLine': { backgroundColor: 'rgba(255, 255, 255, 0.03)' },
  '.cm-activeLineGutter': { backgroundColor: 'var(--surface)', color: 'var(--text-muted)' },
  '&.cm-focused .cm-selectionBackground, .cm-selectionBackground': { backgroundColor: 'var(--selected) !important' },
  '.cm-selectionMatch': { backgroundColor: 'var(--primary-soft)' },
  '.cm-panels': { backgroundColor: 'var(--raised)', color: 'var(--text)' },
}, { dark: true });

interface Props {
  /** the text when the file was opened or read again; a new value replaces what is in the editor */
  text: string;
  /** a number that changes when `text` must be put into the editor again (the file was read again) */
  revision: number;
  language: Language;
  onChange: (text: string) => void;
  onSave: () => void;
}

export function Editor({ text, revision, language, onChange, onSave }: Props) {
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView | null>(null);
  // the latest callbacks, for the editor's listeners, which are made once
  const callbacks = useRef({ onChange, onSave });
  callbacks.current = { onChange, onSave };

  useEffect(() => {
    const state = EditorState.create({
      doc: text,
      extensions: [
        lineNumbers(), highlightActiveLineGutter(), highlightActiveLine(), drawSelection(),
        history(), indentOnInput(), bracketMatching(), highlightSelectionMatches(),
        syntaxHighlighting(highlight), languageSupport(language), theme,
        keymap.of([
          { key: 'Mod-s', preventDefault: true, run: () => { callbacks.current.onSave(); return true; } },
          indentWithTab, ...defaultKeymap, ...historyKeymap, ...searchKeymap,
        ]),
        EditorView.updateListener.of((update) => {
          if (update.docChanged) callbacks.current.onChange(update.state.doc.toString());
        }),
      ],
    });
    view.current = new EditorView({ state, parent: host.current! });
    return () => view.current?.destroy();
    // made again for another language or a file read again; typing changes `text` but not `revision`
  }, [language, revision]);

  return <div className="editor" ref={host} />;
}
