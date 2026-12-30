#include "widgets/sql_editor/sql_editor.h"
#include <QKeyEvent>
#include <algorithm>

namespace choscordb {
void SqlEditor::setupSeveralCursors() {
    SendScintilla(SCI_SETMULTIPLESELECTION, true);
    SendScintilla(SCI_SETADDITIONALSELECTIONTYPING, true);
    SendScintilla(SCI_SETMULTIPASTE, long(SC_MULTIPASTE_EACH));
}
bool SqlEditor::hasSeveralCursors() const {
    return SendScintilla(SCI_GETSELECTIONS) > 1;
}
void SqlEditor::addCursors(CursorCommand command) {
    if (command == CursorCommand::Above || command == CursorCommand::Below) {
        addCursorBeside(command == CursorCommand::Below);
        return;
    }
    SendScintilla(SCI_SETSEARCHFLAGS, 0UL);
    SendScintilla(SCI_TARGETWHOLEDOCUMENT);
    const bool every = command == CursorCommand::AllOccurrences;
    if (!every || SendScintilla(SCI_GETSELECTIONEMPTY))
        SendScintilla(SCI_MULTIPLESELECTADDNEXT);
    if (every)
        SendScintilla(SCI_MULTIPLESELECTADDEACH);
    SendScintilla(SCI_SCROLLCARET);
}
void SqlEditor::addCursorBeside(bool below) {
    const auto count = SendScintilla(SCI_GETSELECTIONS);
    long column = 0, edge = 0;
    for (long index = 0; index < count; ++index) {
        const auto caret = SendScintilla(SCI_GETSELECTIONNCARET, static_cast<unsigned long>(index));
        const auto line = SendScintilla(SCI_LINEFROMPOSITION, static_cast<unsigned long>(caret));
        column = std::max(column, SendScintilla(SCI_GETCOLUMN, static_cast<unsigned long>(caret)));
        edge = index == 0 ? line : below ? std::max(edge, line) : std::min(edge, line);
    }
    const auto target = below ? edge + 1 : edge - 1;
    if (target < 0 || target >= lines())
        return;
    const auto position = SendScintilla(SCI_FINDCOLUMN, static_cast<unsigned long>(target), column);
    SendScintilla(SCI_ADDSELECTION, static_cast<unsigned long>(position), position);
    SendScintilla(SCI_SCROLLCARET);
}
void SqlEditor::keyPressEvent(QKeyEvent* event) {
    if (event->key() == Qt::Key_Escape && hasSeveralCursors()) {
        const auto main = static_cast<unsigned long>(SendScintilla(SCI_GETMAINSELECTION));
        const auto caret = SendScintilla(SCI_GETSELECTIONNCARET, main);
        const auto anchor = SendScintilla(SCI_GETSELECTIONNANCHOR, main);
        SendScintilla(SCI_SETSELECTION, static_cast<unsigned long>(caret), anchor);
        event->accept();
        return;
    }
    QsciScintilla::keyPressEvent(event);
}
}
