#pragma once
#include "widgets/document_io/document_io.h"
#include <QList>
#include <Qsci/qsciscintilla.h>
#include <optional>
#include <utility>
class QAction;

namespace choscordb {
class SqlEditor final : public QsciScintilla {
    Q_OBJECT
  public:
    enum class CursorCommand { NextOccurrence, AllOccurrences, Above, Below };
    explicit SqlEditor(QWidget* parent = nullptr);
    void openFile(const QString& path);
    void openSavedFile(const QString& root, const QString& path);
    void saveFile(const QString& path);
    QString filePath() const { return path_; }
    void relocateFile(const QString& path) { path_ = path; }
    bool isIoBusy() const { return ioBusy_; }
    quint64 revision() const { return revision_; }
    quint64 byteOffset(unsigned int message) const {
        return static_cast<quint64>(SendScintilla(message));
    }
    std::optional<quint64> connectionTarget() const { return connectionTarget_; }
    bool hasAssignedTarget() const { return targetAssigned_; }
    void setConnectionTarget(std::optional<quint64> connection, const QString& label = {}) {
        connectionTarget_ = connection;
        targetLabel_ = label;
        targetAssigned_ = true;
        emit connectionTargetChanged();
    }
    void setDriver(const QString& driver);
    QString targetLabel() const { return targetLabel_; }
    void setProfileId(const QString& id);
    void addCursors(CursorCommand command);
    bool hasSeveralCursors() const;
    void setEditorFont(const QFont& font);
    void setContextActions(QList<QAction*> actions) { contextActions_ = std::move(actions); }
    bool restoreDocument(const QByteArray& sql, const QString& path, quint64 cursor, quint64 anchor,
                         bool modified);
  signals:
    void profileAssociationChanged();
    void connectionTargetChanged();
    void fileOpened(const QString& path, const QString& error);
    void fileSaved(const QString& path, const QString& error);

  protected:
    void changeEvent(QEvent* event) override;
    void keyPressEvent(QKeyEvent* event) override;
    bool viewportEvent(QEvent* event) override;

  private:
    void openFileFrom(const QString& root, const QString& path);
    void createLexer();
    void setupSeveralCursors();
    void addCursorBeside(bool below);
    void applyPalette();
    void updateLineNumberMargin();
    std::optional<quint64> connectionTarget_;
    QString targetLabel_;
    QString driver_;
    bool targetAssigned_ = false;
    QString path_;
    DocumentIo io_;
    quint64 revision_ = 0;
    bool ioBusy_ = false;
    QList<QAction*> contextActions_;
};
}
