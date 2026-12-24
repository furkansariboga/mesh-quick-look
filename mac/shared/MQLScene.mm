#import "MQLScene.h"

// The data stays in the model, which the block keeps alive. No copies.
static NSData *borrow(MQLLoadedModel *owner, const void *bytes, size_t length) {
    return [[NSData alloc] initWithBytesNoCopy:(void *)bytes
                                        length:length
                                   deallocator:^(void *, NSUInteger) { (void)owner; }];
}

static SCNGeometrySource *vectors(NSData *data, SCNGeometrySourceSemantic semantic, NSInteger components) {
    return [SCNGeometrySource geometrySourceWithData:data
                                            semantic:semantic
                                         vectorCount:(NSInteger)data.length / (4 * components)
                                     floatComponents:YES
                                 componentsPerVector:components
                                   bytesPerComponent:4
                                          dataOffset:0
                                          dataStride:4 * components];
}

static SCNGeometryElement *element(MQLLoadedModel *model, const uint32_t *indices, size_t count, SCNGeometryPrimitiveType type) {
    int size = type == SCNGeometryPrimitiveTypeTriangles ? 3 : type == SCNGeometryPrimitiveTypeLine ? 2 : 1;
    return [SCNGeometryElement geometryElementWithData:borrow(model, indices, count * 4)
                                         primitiveType:type
                                        primitiveCount:(NSInteger)(count / size)
                                         bytesPerIndex:4];
}

static CGImageRef makeImage(NSData *pixels, size_t width, size_t height) CF_RETURNS_RETAINED {
    CGDataProviderRef provider = CGDataProviderCreateWithCFData((__bridge CFDataRef)pixels);
    CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGImageRef image = CGImageCreate(width, height, 8, 32, width * 4, space, (CGBitmapInfo)kCGImageAlphaPremultipliedLast, provider, nullptr, true,
                                     kCGRenderingIntentDefault);
    CGColorSpaceRelease(space);
    CGDataProviderRelease(provider);
    return image;
}
static NSData *texture(void) {
    NSMutableData *pixels = [NSMutableData dataWithLength:MQLTextureWidth * MQLTextureHeight * 4];
    mql_texture((uint8_t *)pixels.mutableBytes);
    return pixels;
}
CGImageRef MQLCopyScaleImage(void) { return makeImage([texture() subdataWithRange:NSMakeRange(0, MQLTextureWidth * 4)], MQLTextureWidth, 1); }

SCNNode *MQLMakeBodyNode(MQLLoadedModel *model) {
    MQLModelView v = model.view;
    NSArray *sources = @[
        vectors(borrow(model, v.positions, v.vertexCount * 12), SCNGeometrySourceSemanticVertex, 3),
        vectors(borrow(model, v.normals, v.vertexCount * 12), SCNGeometrySourceSemanticNormal, 3)
    ];
    NSMutableArray<SCNGeometryElement *> *elements = [NSMutableArray array];
    NSMutableArray<SCNMaterial *> *materials = [NSMutableArray array];
    id image = CFBridgingRelease(makeImage(texture(), MQLTextureWidth, MQLTextureHeight));
    void (^add)(const uint32_t *, size_t, SCNGeometryPrimitiveType) = ^(const uint32_t *indices, size_t count, SCNGeometryPrimitiveType type) {
        if (count == 0) return;
        SCNGeometryElement *e = element(model, indices, count, type);
        SCNMaterial *m = [SCNMaterial material];
        m.lightingModelName = SCNLightingModelConstant;
        if (type == SCNGeometryPrimitiveTypeTriangles) {
            m.lightingModelName = SCNLightingModelBlinn;
            // Little shine: it would change the colors of the results.
            m.specular.contents = [NSColor colorWithSRGBRed:0.10 green:0.10 blue:0.10 alpha:1];
            m.shininess = 0.3;
        } else if (type == SCNGeometryPrimitiveTypePoint) {
            e.pointSize = 1;
            e.minimumPointScreenSpaceRadius = 2;
            e.maximumPointScreenSpaceRadius = 4;
        }
        m.diffuse.contents = image;
        m.diffuse.mipFilter = SCNFilterModeNone;
        m.diffuse.minificationFilter = m.diffuse.magnificationFilter = SCNFilterModeLinear;
        m.diffuse.wrapS = m.diffuse.wrapT = SCNWrapModeClamp;
        m.doubleSided = YES;  // shells are seen from both sides
        [elements addObject:e];
        [materials addObject:m];
    };
    add(v.triangles, v.triangleIndexCount, SCNGeometryPrimitiveTypeTriangles);
    add(v.lines, v.lineIndexCount, SCNGeometryPrimitiveTypeLine);
    add(v.points, v.pointCount, SCNGeometryPrimitiveTypePoint);
    SCNGeometry *geometry = [SCNGeometry geometryWithSources:sources elements:elements];
    geometry.materials = materials;
    return [SCNNode nodeWithGeometry:geometry];
}

void MQLSetColors(SCNNode *body, MQLLoadedModel *model, NSData *coordinates) {
    SCNGeometry *old = body.geometry;
    NSMutableArray<SCNGeometrySource *> *sources = [NSMutableArray array];
    for (SCNGeometrySource *s in old.geometrySources)
        if (![s.semantic isEqual:SCNGeometrySourceSemanticTexcoord]) [sources addObject:s];
    [sources addObject:vectors(coordinates, SCNGeometrySourceSemanticTexcoord, 2)];
    SCNGeometry *geometry = [SCNGeometry geometryWithSources:sources elements:old.geometryElements];
    geometry.materials = old.materials;
    body.geometry = geometry;
}

SCNNode *MQLMakeEdgeNode(MQLLoadedModel *model, BOOL onlyShape) {
    MQLModelView v = model.view;
    size_t count = onlyShape ? v.featureIndexCount : v.edgeIndexCount;
    if (count == 0) return nil;
    SCNGeometry *geometry =
        [SCNGeometry geometryWithSources:@[ vectors(borrow(model, v.positions, v.vertexCount * 12), SCNGeometrySourceSemanticVertex, 3) ]
                                elements:@[ element(model, onlyShape ? v.features : v.edges, count, SCNGeometryPrimitiveTypeLine) ]];
    SCNMaterial *m = [SCNMaterial material];
    m.lightingModelName = SCNLightingModelConstant;
    m.diffuse.contents = [NSColor colorWithSRGBRed:0.10 green:0.11 blue:0.13 alpha:1];
    geometry.materials = @[ m ];
    return [SCNNode nodeWithGeometry:geometry];
}
