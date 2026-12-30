#include "widgets/sql_editor/sql_editor.h"
#include "bridge/engine_adapter.h"
#include "design_system/menu/menu.h"
#include "design_system/theme.h"
#include "widgets/document_io/local_files.h"
#include <QContextMenuEvent>
#include <QDragMoveEvent>
#include <QEvent>
#include <QFontDatabase>
#include <QFutureWatcher>
#include <QMenu>
#include <QTimer>
#include <Qsci/qsciabstractapis.h>
#include <Qsci/qscilexerjavascript.h>
#include <Qsci/qscilexersql.h>

#include <QStringDecoder>
namespace choscordb {
namespace {
class KeywordApis final : public QsciAbstractAPIs {
  public:
    KeywordApis(QsciLexer* lexer, QString driver)
        : QsciAbstractAPIs(lexer), driver_(std::move(driver)) {}
    void updateAutoCompletionList(const QStringList& context, QStringList& list) override {
        if (context.size() == 1)
            list.append(EngineAdapter::keywordCompletions(context.last(), driver_));
    }
    QStringList callTips(const QStringList&, int, QsciScintilla::CallTipsStyle,
                         QList<int>&) override {
        return {};
    }

  private:
    QString driver_;
};
class ScriptLexer final : public QsciLexerJavaScript {
  public:
    ScriptLexer(const QStringList& words, QObject* parent)
        : QsciLexerJavaScript(parent), words_(words.join(QLatin1Char(' ')).toUtf8()) {}
    const char* keywords(int set) const override { return set == 1 ? words_.constData() : nullptr; }

  private:
    QByteArray words_;
};
struct CodeStyles {
    QList<int> keywords, strings, numbers, comments;
};
CodeStyles codeStyles(const QsciLexer& lexer) {
    if (qobject_cast<const QsciLexerSQL*>(&lexer))
        return {{QsciLexerSQL::Keyword},
                {QsciLexerSQL::SingleQuotedString},
                {QsciLexerSQL::Number},
                {QsciLexerSQL::Comment, QsciLexerSQL::CommentLine, QsciLexerSQL::CommentDoc}};
    return {{QsciLexerJavaScript::Keyword},
            {QsciLexerJavaScript::SingleQuotedString, QsciLexerJavaScript::DoubleQuotedString,
             QsciLexerJavaScript::Regex, QsciLexerJavaScript::UnclosedString},
            {QsciLexerJavaScript::Number},
            {QsciLexerJavaScript::Comment, QsciLexerJavaScript::CommentLine,
             QsciLexerJavaScript::CommentDoc, QsciLexerJavaScript::CommentLineDoc}};
}
}
SqlEditor::SqlEditor(QWidget* parent) : QsciScintilla(parent) {
    setUtf8(true);
    setAccessibleName(tr("SQL editor"));
    setFrameShape(QFrame::NoFrame);
    const auto font =
        design::resolveTypography(design::TextStyle::Body, design::FontDesign::Monospaced);
    setMarginType(0, QsciScintilla::NumberMargin);
    updateLineNumberMargin();
    setBraceMatching(QsciScintilla::SloppyBraceMatch);
    setAutoIndent(true);
    setIndentationWidth(4);
    setTabWidth(4);
    setIndentationsUseTabs(false);
    setFolding(QsciScintilla::PlainFoldStyle);
    setCaretLineVisible(true);
    SendScintilla(SCI_SETSCROLLWIDTH, 1);
    SendScintilla(SCI_SETSCROLLWIDTHTRACKING, true);
    setupSeveralCursors();
    createLexer();
    setEditorFont(font);
    setAutoCompletionSource(QsciScintilla::AcsAll);
    setAutoCompletionCaseSensitivity(false);
    setAutoCompletionThreshold(2);
    connect(this, &QsciScintilla::textChanged, this, [this] { ++revision_; });
    connect(this, &QsciScintilla::linesChanged, this, &SqlEditor::updateLineNumberMargin);
    applyPalette();
}
void SqlEditor::createLexer() {
    const auto words = EngineAdapter::scriptKeywords(driver_);
    auto* previous = lexer();
    QsciLexer* next = words.isEmpty() ? static_cast<QsciLexer*>(new QsciLexerSQL(this))
                                      : new ScriptLexer(words, this);
    setLexer(next);
    new KeywordApis(next, driver_);
    delete previous;
}
void SqlEditor::setDriver(const QString& driver) {
    if (driver.isEmpty() || driver == driver_)
        return;
    driver_ = driver;
    createLexer();
    setEditorFont(font());
    applyPalette();
}
bool SqlEditor::viewportEvent(QEvent* event) {
    if (event->type() == QEvent::DragEnter || event->type() == QEvent::DragMove) {
        const auto* drag = static_cast<QDragMoveEvent*>(event);
        if (!dataFiles(*drag->mimeData()).isEmpty()) {
            event->ignore();
            return false;
        }
    }
    if (event->type() == QEvent::ContextMenu) {
        auto* context = static_cast<QContextMenuEvent*>(event);
        if (!contextActions_.isEmpty()) {
            QMenu menu(this);
            for (auto* action : contextActions_) {
                if (action)
                    menu.addAction(action);
                else
                    menu.addSeparator();
            }
            design::execContextMenu(menu, context->globalPos());
        } else if (auto* menu = createStandardContextMenu()) {
            design::execContextMenu(*menu, context->globalPos());
            delete menu;
        }
        context->accept();
        return true;
    }
    return QsciScintilla::viewportEvent(event);
}
bool SqlEditor::restoreDocument(const QByteArray& sql, const QString& path, quint64 cursor,
                                quint64 anchor, bool modified) {
    if (ioBusy_)
        return false;
    const auto boundary = [&sql](quint64 offset) {
        return offset <= static_cast<quint64>(sql.size()) &&
               (offset == static_cast<quint64>(sql.size()) ||
                (static_cast<unsigned int>(sql.at(static_cast<qsizetype>(offset))) & 0xc0U) !=
                    0x80U);
    };
    if (!sql.isValidUtf8() || !boundary(cursor) || !boundary(anchor))
        return false;
    setConnectionTarget(std::nullopt);
    SendScintilla(SCI_CLEARALL);
    SendScintilla(SCI_ADDTEXT, static_cast<uintptr_t>(sql.size()), sql.constData());
    SendScintilla(SCI_EMPTYUNDOBUFFER);
    path_ = path;
    setModified(modified);
    SendScintilla(SCI_SETSEL, static_cast<unsigned long>(anchor), static_cast<long>(cursor));
    return true;
}
void SqlEditor::setEditorFont(const QFont& requestedFont) {
    auto font = requestedFont;
    if (font.pixelSize() > 0) {
        font.setPointSizeF(font.pixelSize() * 72.0 / logicalDpiY());
    }
    QWidget::setFont(font);
    setMarginsFont(font);
    if (lexer()) {
        for (int style = 0; style < 128; ++style) {
            if (lexer()->description(style).isEmpty())
                continue;
            const auto previous = lexer()->font(style);
            auto styled = font;
            styled.setBold(previous.bold());
            styled.setItalic(previous.italic());
            styled.setUnderline(previous.underline());
            lexer()->setFont(styled, style);
        }
        lexer()->setDefaultFont(font);
    }
    setExtraAscent(0);
    setExtraDescent(0);
    const auto naturalHeight = SendScintilla(SCI_TEXTHEIGHT, 0UL);
    const auto lineHeight =
        design::typographySpec(design::TextStyle::Body, design::FontDesign::Monospaced).lineHeight;
    const auto padding = qMax(0, lineHeight - static_cast<int>(naturalHeight));
    setExtraAscent(padding / 2);
    setExtraDescent(padding - padding / 2);
    updateLineNumberMargin();
}
void SqlEditor::updateLineNumberMargin() {
    const auto digits = qMax<qsizetype>(3, QString::number(lines()).size());
    setMarginWidth(0, QString(digits, QChar('0')));
}
void SqlEditor::setProfileId(const QString& id) {
    if (property("profileId").toString() == id)
        return;
    setProperty("profileId", id);
    emit profileAssociationChanged();
}
void SqlEditor::openFile(const QString& path) {
    openFileFrom({}, path);
}
void SqlEditor::openSavedFile(const QString& root, const QString& path) {
    openFileFrom(root, path);
}
void SqlEditor::openFileFrom(const QString& root, const QString& path) {
    if (ioBusy_) {
        QTimer::singleShot(0, this, [this, path] {
            emit fileOpened(path, tr("Another file operation is active."));
        });
        return;
    }
    ioBusy_ = true;
    const auto revision = revision_;
    auto* watcher = new QFutureWatcher<DocumentIoResult>(this);
    connect(watcher, &QFutureWatcher<DocumentIoResult>::finished, this,
            [this, watcher, path, revision] {
                const auto result = watcher->result();
                watcher->deleteLater();
                ioBusy_ = false;
                QString error = result.error;
                if (error.isEmpty() && revision != revision_)
                    error = tr("Document changed while loading; loaded text was discarded.");
                if (error.isEmpty()) {
                    QStringDecoder decoder(QStringDecoder::Utf8, QStringConverter::Flag::Stateless);
                    const QString decoded = decoder.decode(result.bytes);
                    if (decoder.hasError())
                        error = tr("File is not valid UTF-8.");
                    else {
                        setText(decoded);
                        setModified(false);
                        path_ = path;
                    }
                }
                emit fileOpened(path, error);
            });
    watcher->setFuture(root.isEmpty() ? io_.read(path) : io_.readSaved(root, path));
}
void SqlEditor::saveFile(const QString& path) {
    if (ioBusy_) {
        QTimer::singleShot(0, this, [this, path] {
            emit fileSaved(path, tr("Another file operation is active."));
        });
        return;
    }
    ioBusy_ = true;
    const auto revision = revision_;
    const auto bytes = text().toUtf8();
    auto* watcher = new QFutureWatcher<DocumentIoResult>(this);
    connect(watcher, &QFutureWatcher<DocumentIoResult>::finished, this,
            [this, watcher, path, revision] {
                const auto result = watcher->result();
                watcher->deleteLater();
                ioBusy_ = false;
                if (result.error.isEmpty()) {
                    path_ = path;
                    if (revision == revision_)
                        setModified(false);
                }
                emit fileSaved(path, result.error);
            });
    watcher->setFuture(io_.write(path, bytes));
}
void SqlEditor::applyPalette() {
    const auto base = palette().color(QPalette::Base);
    const auto foreground = palette().color(QPalette::Text);
    setPaper(base);
    setColor(foreground);
    lexer()->setDefaultPaper(base);
    lexer()->setDefaultColor(foreground);
    lexer()->setPaper(base, -1);
    lexer()->setColor(foreground, -1);
    const auto colors = design::resolvedThemeForWidget(*this).colors;
    const auto readable = [&](const QColor& color) {
        return design::contrastRatio(color, base) >= 4.5 ? color : foreground;
    };
    const auto styles = codeStyles(*lexer());
    for (const auto& [list, color] : {std::pair{styles.keywords, colors.codeKeyword},
                                      std::pair{styles.strings, colors.codeString},
                                      std::pair{styles.numbers, colors.codeNumber},
                                      std::pair{styles.comments, colors.codeComment}})
        for (const auto style : list)
            lexer()->setColor(readable(color), style);
    setMarginsBackgroundColor(base);
    setMarginsForegroundColor(foreground);
    setFoldMarginColors(base, base);
    setCaretForegroundColor(foreground);
    setCaretLineBackgroundColor(colors.elevated);
    const auto selection = design::composite(design::withOpacity(colors.brand, 0.25), base);
    setSelectionBackgroundColor(selection);
    setSelectionForegroundColor(palette().color(QPalette::HighlightedText));
    SendScintilla(SCI_SETADDITIONALCARETFORE, foreground);
    SendScintilla(SCI_SETADDITIONALSELBACK, selection);
    SendScintilla(SCI_SETADDITIONALSELFORE, palette().color(QPalette::HighlightedText));
    setMatchedBraceBackgroundColor(palette().color(QPalette::Highlight));
    setMatchedBraceForegroundColor(palette().color(QPalette::HighlightedText));
}
void SqlEditor::changeEvent(QEvent* event) {
    QsciScintilla::changeEvent(event);
    if (event->type() == QEvent::PaletteChange && lexer())
        applyPalette();
}
}
