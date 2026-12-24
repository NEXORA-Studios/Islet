#pragma once

#include <QFile>
#include <QQuickPaintedItem>
#include <QString>
#include <QTimer>

class IsletBridgeItem : public QQuickPaintedItem
{
    Q_OBJECT
    Q_PROPERTY(QString source READ source WRITE setSource NOTIFY sourceChanged)

public:
    explicit IsletBridgeItem(QQuickItem *parent = nullptr);

    void paint(QPainter *painter) override;
    QString source() const { return m_source; }
    void setSource(const QString &source);

signals:
    void sourceChanged();

private slots:
    void tick();

private:
    void ensureMapped();
    void unmap();
    quint64 headerSequence() const;

    QString m_source;
    QFile m_file;
    uchar *m_data = nullptr;
    qint64 m_size = 0;
    QTimer m_timer;
    quint32 m_width = 0;
    quint32 m_height = 0;
    quint32 m_stride = 0;
    quint32 m_format = 0;
    quint64 m_lastSequence = 0;
};
