#pragma once

class QPlainTextEdit;
class QString;
class QTextEdit;

namespace choscordb::design {
void configureRichTextArea(QTextEdit& editor);
void configureCodePreview(QPlainTextEdit& preview);
void showCodePreview(QPlainTextEdit& preview, const QString& code);
}
