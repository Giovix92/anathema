import os,shutil,sys,plistlib,glob
E3=os.path.expanduser('~/kdk3/kdk_files/System/Library/Extensions'); E2=os.path.expanduser('~/kdk2/kdk_files/System/Library/Extensions')
OUT=os.path.expanduser('~/m27kc/ext_ovr'); os.makedirs(OUT,exist_ok=True)
old=b'__ZN12IOUserClient21copyClientEntitlementEP4taskPKc\0'
new=b'__ZN9OSBoolean11withBooleanEb\0'; new=new+b'\0'*(len(old)-len(new))
want={'com.apple.filesystems.lifs':'lifs','com.apple.iokit.CoreAnalyticsFamily':'CoreAnalyticsFamily','com.apple.iokit.IOHIDFamily':'IOHIDFamily','com.apple.iokit.IOGraphicsFamily':'IOGraphicsFamily','com.apple.AppleGPUWrangler':'AppleGPUWrangler','com.apple.AppleGraphicsDeviceControl':'AppleGraphicsDeviceControl','com.apple.iokit.IOAcceleratorFamily2':'IOAcceleratorFamily2'}
# find bundles: first match in E3 then E2 (kcbuild order), print both
for bid,name in want.items():
    hits=[]
    for E in (E3,E2):
        for ip in glob.glob(E+'/**/Info.plist',recursive=True):
            if not (ip.endswith('.kext/Contents/Info.plist') or ip.endswith('.kext/Info.plist')): continue
            try: p=plistlib.load(open(ip,'rb'))
            except Exception: continue
            if p.get('CFBundleIdentifier')==bid: hits.append(ip[:ip.rindex('.kext/')+5])
    src=hits[0]
    dst=os.path.join(OUT,name+'.kext')
    if os.path.exists(dst): shutil.rmtree(dst)
    shutil.copytree(src,dst,ignore=shutil.ignore_patterns('PlugIns','*.dSYM'))
    flat=not os.path.isdir(dst+'/Contents')
    ex=plistlib.load(open(dst+('/Info.plist' if flat else '/Contents/Info.plist'),'rb'))['CFBundleExecutable']
    f=dst+('/' if flat else '/Contents/MacOS/')+ex; d=open(f,'rb').read(); n=d.count(old)
    open(f,'wb').write(d.replace(old,new)); print(bid,src.replace(os.path.expanduser('~'),'~'),'renamed',n)
