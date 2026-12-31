#pragma once
#include <QByteArray>
#include <QFuture>
#include <QObject>
#include <QString>
namespace choscordb {
struct DocumentIoResult {
    QByteArray bytes;
    QString error;
};
struct DocumentPathStatus {
    bool exists = false;
    QString error;
};
DocumentPathStatus documentPathStatus(const QString& path);
class DocumentIo final : public QObject {
    Q_OBJECT
  public:
    using QObject::QObject;
    QFuture<DocumentIoResult> read(QString path) const;
    QFuture<DocumentIoResult> readSaved(QString root, QString path) const;
    QFuture<DocumentIoResult> write(QString path, QByteArray bytes) const;
    QFuture<DocumentIoResult> readCell(QString path) const;
    QFuture<DocumentIoResult> writeCell(QString path, QByteArray bytes) const;
};
}
