#include "design_system/text_area/text_area_style.h"
#include "design_system/fonts/fonts.h"
#include "design_system/style/style_resource.h"

#include <QPlainTextEdit>
#include <QTextDocument>
#include <QTextEdit>

namespace choscordb::design {
void configureRichTextArea(QTextEdit& editor) {
    editor.document()->setDefaultStyleSheet(
        loadStyleSheet(QStringLiteral("text_area/configure_rich_text_area.qss")));
}
void configureCodePreview(QPlainTextEdit& preview) {
    preview.setReadOnly(true);
    preview.setProperty("designRole", "codePreview");
    preview.setFont(resolveTypography(TextStyle::Body, FontDesign::Monospaced));
    preview.setFrameShape(QFrame::NoFrame);
}
}
