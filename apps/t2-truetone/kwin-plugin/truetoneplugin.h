// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Julian A. <jul.alx@outlook.com>

#pragma once

#include <kwin/plugin.h>

#include <QDBusContext>
#include <QDBusServiceWatcher>
#include <QString>
#include <QVector3D>

#include <memory>

namespace KWin
{
class BackendOutput;
}

class TrueTonePlugin : public KWin::Plugin, protected QDBusContext
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.kait2en.KWin.TrueTone")

public:
    explicit TrueTonePlugin();
    ~TrueTonePlugin() override;

public Q_SLOTS:
    Q_SCRIPTABLE void SetChannelFactors(double red, double green, double blue);
    Q_SCRIPTABLE void Reset();
    Q_SCRIPTABLE bool HasInternalOutput() const;
    Q_SCRIPTABLE QString InternalOutputName() const;
    Q_SCRIPTABLE QString Version() const;

private:
    void applyToInternalOutputs(const QVector3D &factors) const;
    void trackOutput(KWin::BackendOutput *output);
    void onClientUnregistered(const QString &serviceName);

    QVector3D m_factors{1.0f, 1.0f, 1.0f};
    bool m_active = false;
    QString m_ownerService;
    QDBusServiceWatcher m_watcher;
};

class TrueTonePluginFactory : public KWin::PluginFactory
{
    Q_OBJECT
    Q_PLUGIN_METADATA(IID PluginFactory_iid FILE "metadata.json")
    Q_INTERFACES(KWin::PluginFactory)

public:
    explicit TrueTonePluginFactory() = default;
    std::unique_ptr<KWin::Plugin> create() const override;
};
