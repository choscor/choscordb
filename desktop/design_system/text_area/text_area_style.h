#pragma once

class QPlainTextEdit;
class QTextEdit;

namespace choscordb::design {
void configureRichTextArea(QTextEdit& editor);
void configureCodePreview(QPlainTextEdit& preview);
}
