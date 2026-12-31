#pragma once
#include <QByteArray>
#include <QByteArrayView>
#include <QList>
#include <QString>
#include <vector>

namespace choscordb {
struct JsonPreviewNode {
    qsizetype parent = -1;
    QString key, value, kind;
};
struct ValuePreview {
    QString kind, summary, pretty, minified, imageFormat;
    QList<JsonPreviewNode> nodes;
    QByteArray pageImage;
    int pdfPages = 0;
};
struct ValuePreviewRows {
    std::vector<quint32> boundaries;
    qsizetype end = 0;
};
ValuePreviewRows valuePreviewRows(const QByteArray& bytes, bool binary, bool moreFollows);
QString valuePreviewRowText(QByteArrayView bytes, bool binary);
struct PdfPage {
    QByteArray png;
    QString error;
};
}
